//! Shared arithmetic for native-byte Blend mode strategies.

use crate::raster::GenericImageView;

use crate::checked_dims::CheckedDims;
use crate::compute::Architecture;
use crate::compute::pool_cpu::helpers::allocation::{try_buffer_with_capacity, try_filled_buffer};
use crate::compute::pool_cpu::helpers::bytes::hidden_lanes::default_hidden_lanes_for_bytes;
use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::compute::registry::support::{OperationId, StrategySelection};
use crate::error::PilError;
use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{DynamicImage, Mode, RgbImage};

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx_fma;
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) mod neon;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &DynamicImage,
    other: &DynamicImage,
    mode: Mode,
    alpha: f64,
    channels: u8,
) -> Result<DynamicImage, PilError> {
    let (width, height) = (source.width(), source.height());
    let dimensions = CheckedDims::new_allow_empty(width, height, channels)?;
    let source_bytes = source.as_bytes().get(..dimensions.total_bytes());
    let other_bytes = other.as_bytes().get(..dimensions.total_bytes());
    let (Some(source_bytes), Some(other_bytes)) = (source_bytes, other_bytes) else {
        return Err(PilError::ValueError("images do not match".into()));
    };
    if source.mode() != mode || source.dimensions() != other.dimensions() {
        return Err(PilError::ValueError("images do not match".into()));
    }
    blend_bytes(width, height, mode, alpha, source_bytes, other_bytes)
}

/// Blend the base and input LAB rasters through the portable byte strategy.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute_lab_samples(
    base: &RgbImage,
    source: &RgbImage,
    alpha: f64,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::strategy::require_operation_mode(selection, OperationId::BlendModule, Mode::ImageLab8)?;
    if selection.implementation.architecture != Architecture::Default {
        return Err(PilError::InternalError(
            "LAB Blend selected an undeclared architecture".into(),
        ));
    }
    if source.dimensions() != base.dimensions() {
        return Err(PilError::ValueError("images do not match".into()));
    }
    let dimensions = CheckedDims::new_allow_empty(base.width(), base.height(), 3)?;
    if source.as_raw().len() < dimensions.total_bytes()
        || base.as_raw().len() < dimensions.total_bytes()
    {
        return Err(PilError::ValueError("images do not match".into()));
    }
    crate::compute::record_pipeline_operation_selection(selection);
    let mut output = blend_bytes(
        base.width(),
        base.height(),
        Mode::ImageLab8,
        alpha,
        &base.as_raw()[..dimensions.total_bytes()],
        &source.as_raw()[..dimensions.total_bytes()],
    )?;
    let dimensions = (base.width() as usize, base.height() as usize);
    let lanes = blend_hidden_lanes(
        Mode::ImageLab8,
        base.hidden_pixel_lanes(),
        source.hidden_pixel_lanes(),
        base.as_raw(),
        source.as_raw(),
        dimensions,
        alpha as f32,
    )?;
    if !output.replace_hidden_pixel_lanes(lanes) {
        return Err(PilError::InternalError(
            "LAB Blend output physical lanes did not match its mode".into(),
        ));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn attach_hidden_lanes(
    source: &DynamicImage,
    other: &DynamicImage,
    mode: Mode,
    alpha: f32,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    let dimensions = (source.width() as usize, source.height() as usize);
    let lanes = blend_hidden_lanes(
        mode,
        source.hidden_pixel_lanes(),
        other.hidden_pixel_lanes(),
        source.as_bytes(),
        other.as_bytes(),
        dimensions,
        alpha,
    )?;
    if !output.replace_hidden_pixel_lanes(lanes) {
        return Err(PilError::InternalError(
            "Blend output physical lanes did not match its mode".into(),
        ));
    }
    Ok(())
}

/// Mirrors the physical-row blend for bytes omitted from a compact carrier.
// VERIFY: source=reviewed@2027-01-02/blend-canonical-lanes; allocation=fallible; parity=pass@2027-01-02/native-arm64-blend; benchmark=pass@2027-01-02/blend-la-default
fn blend_hidden_lanes(
    mode: Mode,
    left: Option<&HiddenPixelLanes>,
    right: Option<&HiddenPixelLanes>,
    left_bytes: &[u8],
    right_bytes: &[u8],
    dimensions: (usize, usize),
    alpha: f32,
) -> Result<Option<HiddenPixelLanes>, PilError> {
    let Some(lane_count) = mode.hidden_pixel_lane_count() else {
        return Ok(None);
    };
    let pixel_count = dimensions
        .0
        .checked_mul(dimensions.1)
        .ok_or_else(|| PilError::DimensionError("Blend lane extent overflow".into()))?;
    if let Some(lanes) =
        left.filter(|lanes| lanes.lane_count() != lane_count || lanes.pixel_count() != pixel_count)
    {
        return Err(PilError::InternalError(format!(
            "Blend source hidden lane shape is {} lanes across {} pixels, expected {lane_count} lanes across {pixel_count} pixels",
            lanes.lane_count(),
            lanes.pixel_count(),
        )));
    }
    if let Some(lanes) =
        right.filter(|lanes| lanes.lane_count() != lane_count || lanes.pixel_count() != pixel_count)
    {
        return Err(PilError::InternalError(format!(
            "Blend input hidden lane shape is {} lanes across {} pixels, expected {lane_count} lanes across {pixel_count} pixels",
            lanes.lane_count(),
            lanes.pixel_count(),
        )));
    }
    if alpha == 0.0 {
        return left.map(HiddenPixelLanes::try_clone).transpose();
    }
    if alpha == 1.0 {
        return right.map(HiddenPixelLanes::try_clone).transpose();
    }
    if pixel_count == 0 || (left.is_none() && right.is_none()) {
        return Ok(None);
    }
    // LA-family omitted lanes repeat the first logical sample. Blending
    // canonical lanes therefore produces the output's first sample again.
    if lane_count == 2
        && left.is_none_or(|lanes| lanes.repeats_first_sample(left_bytes))
        && right.is_none_or(|lanes| lanes.repeats_first_sample(right_bytes))
    {
        return Ok(None);
    }
    let left_fallback = if left.is_none() {
        default_hidden_lanes_for_bytes(mode, left_bytes, pixel_count)?
    } else {
        None
    };
    let right_fallback = if right.is_none() {
        default_hidden_lanes_for_bytes(mode, right_bytes, pixel_count)?
    } else {
        None
    };
    let left = left
        .or(left_fallback.as_ref())
        .ok_or_else(|| PilError::InternalError("Blend omitted left physical-lane state".into()))?;
    let right = right
        .or(right_fallback.as_ref())
        .ok_or_else(|| PilError::InternalError("Blend omitted right physical-lane state".into()))?;
    let lanes = left
        .zip_map_clipped(right, dimensions, dimensions, dimensions, |left, right| {
            blend_raw_sample(left, right, alpha)
        })?
        .ok_or_else(|| {
            PilError::InternalError("Blend physical lane extents did not match".into())
        })?;
    Ok(Some(lanes))
}

// TODO(pillow-rs#3ptb): Freeze Blend cases for narrowed endpoints, LAB raw
// channel arithmetic, LAB Contrast, and float32 contraction boundaries. Pillow
// source alone does not establish how its pinned build rounds these cases.
// VERIFY: source=reviewed@2027-01-02/blend-iterator; allocation=fallible; parity=pass@2027-01-02/native-arm64-blend; benchmark=pass@2027-01-02/blend-scalar-workloads
fn blend_bytes(
    width: u32,
    height: u32,
    mode: Mode,
    alpha: f64,
    source_bytes: &[u8],
    other_bytes: &[u8],
) -> Result<DynamicImage, PilError> {
    // Pillow's binding narrows alpha to C float before its endpoint checks.
    let alpha = alpha as f32;
    // Pillow blends the stored channel bytes directly; LAB has no color-space
    // normalization in the ImagingBlend kernel.
    let output = if alpha == 0.0 {
        try_copy_bytes(source_bytes)?
    } else if alpha == 1.0 {
        try_copy_bytes(other_bytes)?
    } else {
        let mut output = try_buffer_with_capacity(source_bytes.len())?;
        output.extend(
            source_bytes
                .iter()
                .zip(other_bytes)
                .map(|(&left, &right)| blend_raw_sample(left, right, alpha)),
        );
        output
    };
    crate::compute::pool_cpu::ops::composite::helpers::native_bytes::construct(
        width, height, mode, output,
    )
}

// VERIFY: source=reviewed@2027-01-02/blend-saturating-cast; parity=pass@2027-01-02/native-arm64-blend; benchmark=pass@2027-01-02/blend-scalar-workloads
#[inline]
pub(super) fn blend_raw_sample(left: u8, right: u8, alpha: f32) -> u8 {
    let left = f32::from(left);
    // Rust's float-to-u8 conversion saturates at the byte bounds and maps
    // NaN to zero, matching the preceding clamp and conversion.
    crate::compute::pool_cpu::helpers::bytes::blend::blend_float(
        left,
        f32::from(right) - left,
        alpha,
    ) as u8
}

/// Executes the archived sixteen-byte FMA loop with the selected arch kernel.
/// The closure is statically dispatched and monomorphized into this loop.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64"))]
#[inline(always)]
pub(super) fn execute_vector<F>(
    source: &DynamicImage,
    other: &DynamicImage,
    mode: Mode,
    channels: u8,
    alpha: f64,
    mut blend_block: F,
) -> Result<DynamicImage, PilError>
where
    F: FnMut([u8; 16], [u8; 16], f32) -> [u8; 16],
{
    let (width, height) = (source.width(), source.height());
    let dimensions = CheckedDims::new_allow_empty(width, height, channels)?;
    let source_bytes = source.as_bytes().get(..dimensions.total_bytes());
    let other_bytes = other.as_bytes().get(..dimensions.total_bytes());
    let (Some(source_bytes), Some(other_bytes)) = (source_bytes, other_bytes) else {
        return Err(PilError::InternalError(
            "native Blend storage is too short".into(),
        ));
    };
    let alpha = alpha as f32;
    if source.mode() != mode || !alpha.is_finite() {
        return Err(PilError::InternalError(
            "native Blend strategy received an invalid prepared layout".into(),
        ));
    }
    if source_bytes.is_empty() {
        crate::compute::record_pipeline_operation_path("native-copy");
        return crate::compute::pool_cpu::ops::composite::helpers::native_bytes::construct(
            width,
            height,
            mode,
            Vec::new(),
        );
    }

    let mut output = try_filled_buffer(source_bytes.len(), 0u8)?;
    let mut source_chunks = source_bytes.chunks_exact(16);
    let mut other_chunks = other_bytes.chunks_exact(16);
    let mut output_chunks = output.chunks_exact_mut(16);
    for ((source, other), output) in source_chunks
        .by_ref()
        .zip(other_chunks.by_ref())
        .zip(output_chunks.by_ref())
    {
        let source: [u8; 16] = source.try_into().expect("complete vector");
        let other: [u8; 16] = other.try_into().expect("complete vector");
        output.copy_from_slice(&blend_block(source, other, alpha));
    }

    let remainder = output_chunks.into_remainder();
    let mut vector_blocks = source_bytes.len() / 16;
    let scalar_tail = if remainder.len() >= 8 {
        let mut source_block = [0u8; 16];
        let mut other_block = [0u8; 16];
        source_block[..remainder.len()].copy_from_slice(source_chunks.remainder());
        other_block[..remainder.len()].copy_from_slice(other_chunks.remainder());
        remainder
            .copy_from_slice(&blend_block(source_block, other_block, alpha)[..remainder.len()]);
        vector_blocks += 1;
        0
    } else {
        for ((output, &source), &other) in remainder
            .iter_mut()
            .zip(source_chunks.remainder())
            .zip(other_chunks.remainder())
        {
            *output = blend_raw_sample(source, other, alpha);
        }
        remainder.len()
    };
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail as u64);
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::pool_cpu::ops::composite::helpers::native_bytes::construct(
        width, height, mode, output,
    )
}

/// Executes complete 64-byte dword blocks and blends the byte tail scalarly.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
#[inline(always)]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(super) fn execute_vector_avx512f<F>(
    source: &DynamicImage,
    other: &DynamicImage,
    mode: Mode,
    channels: u8,
    alpha: f64,
    mut blend_block: F,
) -> Result<DynamicImage, PilError>
where
    F: FnMut([u8; 64], [u8; 64], f32) -> [u8; 64],
{
    let (width, height) = (source.width(), source.height());
    let dimensions = CheckedDims::new_allow_empty(width, height, channels)?;
    let source_bytes = source.as_bytes().get(..dimensions.total_bytes());
    let other_bytes = other.as_bytes().get(..dimensions.total_bytes());
    let (Some(source_bytes), Some(other_bytes)) = (source_bytes, other_bytes) else {
        return Err(PilError::InternalError(
            "AVX-512F Blend storage is too short".into(),
        ));
    };
    let alpha = alpha as f32;
    if source.mode() != mode || !alpha.is_finite() {
        return Err(PilError::InternalError(
            "AVX-512F Blend strategy received an invalid prepared layout".into(),
        ));
    }
    if source_bytes.is_empty() {
        crate::compute::record_pipeline_operation_path("native-copy");
        return crate::compute::pool_cpu::ops::composite::helpers::native_bytes::construct(
            width,
            height,
            mode,
            Vec::new(),
        );
    }

    let mut output = try_filled_buffer(source_bytes.len(), 0u8)?;
    let vector_end = source_bytes.len() / 64 * 64;
    for start in (0..vector_end).step_by(64) {
        let left: [u8; 64] = source_bytes[start..start + 64]
            .try_into()
            .expect("complete AVX-512F Blend block");
        let right: [u8; 64] = other_bytes[start..start + 64]
            .try_into()
            .expect("complete AVX-512F Blend block");
        output[start..start + 64].copy_from_slice(&blend_block(left, right, alpha));
    }
    for (index, output) in output[vector_end..].iter_mut().enumerate() {
        *output = blend_raw_sample(
            source_bytes[vector_end + index],
            other_bytes[vector_end + index],
            alpha,
        );
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_end / 64) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((source_bytes.len() - vector_end) as u64);
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::pool_cpu::ops::composite::helpers::native_bytes::construct(
        width, height, mode, output,
    )
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_selected(
    source: &DynamicImage,
    other: &DynamicImage,
    mode: Mode,
    channels: u8,
    alpha: f64,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::strategy::require_operation_mode(selection, OperationId::BlendModule, mode)?;
    if source.mode() != mode || source.dimensions() != other.dimensions() {
        return Err(PilError::ValueError("images do not match".into()));
    }
    let mut output = match selection.implementation.architecture {
        Architecture::Default => execute(source, other, mode, alpha, channels),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F if vector_mode(mode) => {
            avx512f::execute(source, other, mode, channels, alpha, selection)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::AvxFma if vector_mode(mode) => {
            avx_fma::execute(source, other, mode, channels, alpha)
        }
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        Architecture::Neon if vector_mode(mode) => {
            neon::execute(source, other, mode, channels, alpha)
        }
        architecture => Err(PilError::InternalError(format!(
            "unbound {architecture:?} Blend strategy for mode {mode:?}"
        ))),
    }?;
    attach_hidden_lanes(source, other, mode, alpha as f32, &mut output)?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64"))]
fn vector_mode(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageLaPremultiplied8
            | Mode::ImageRgb8
            | Mode::ImageHsv8
            | Mode::ImageYCbCr8
            | Mode::ImageRgba8
            | Mode::ImageCmyk8
            | Mode::ImageRgbPremultiplied8
            | Mode::ImageRgbx8
    )
}
