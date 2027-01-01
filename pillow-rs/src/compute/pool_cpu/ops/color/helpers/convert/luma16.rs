//! Native u16 Convert outputs shared by the four exact I;16 source strategies.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::{
    Architecture,
    registry::support::{ImplementationSupport, OperationId, StrategyGuard},
};
use crate::error::PilError;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, Luma, LumaA, Mode, Rgb, RgbImage, Rgba,
    RgbaImage,
};
use wide::{u16x8, u32x8};

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;

type Samples = ImageBuffer<Luma<u16>, Vec<u16>>;

const SSE2_AVAILABLE: bool = cfg!(any(
    target_arch = "x86_64",
    all(target_arch = "x86", target_feature = "sse2")
));
const AVX512F_AVAILABLE: bool = cfg!(any(target_arch = "x86_64", target_arch = "x86"));
const AVX512F_TARGETS: &[Mode] = &[
    Mode::ImageLuma8,
    Mode::ImageLumaA8,
    Mode::ImageRgb8,
    Mode::ImageRgba8,
    Mode::ImageRgbx8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageHsv8,
    Mode::ImageI32,
    Mode::ImageF32,
    Mode::ImagePalette8,
    Mode::ImagePaletteAlpha8,
];

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
const fn target_architecture_support(mode: Mode, target: Mode) -> [ImplementationSupport; 3] {
    [
        ImplementationSupport::cpu(
            OperationId::Convert,
            mode,
            Architecture::Sse2,
            SSE2_AVAILABLE,
            &[Architecture::Sse2],
            StrategyGuard::ConvertTargetMode(target),
        ),
        ImplementationSupport::cpu(
            OperationId::Convert,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            StrategyGuard::ConvertTargetMode(target),
        ),
        ImplementationSupport::cpu(
            OperationId::Convert,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            StrategyGuard::ConvertTargetMode(target),
        ),
    ]
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
const fn flatten_architecture_support(
    luma: [ImplementationSupport; 3],
    luma_alpha: [ImplementationSupport; 3],
    rgb: [ImplementationSupport; 3],
    rgba: [ImplementationSupport; 3],
    rgbx: [ImplementationSupport; 3],
    cmyk: [ImplementationSupport; 3],
    i32: [ImplementationSupport; 3],
    f32: [ImplementationSupport; 3],
) -> [ImplementationSupport; 24] {
    [
        luma[0],
        luma[1],
        luma[2],
        luma_alpha[0],
        luma_alpha[1],
        luma_alpha[2],
        rgb[0],
        rgb[1],
        rgb[2],
        rgba[0],
        rgba[1],
        rgba[2],
        rgbx[0],
        rgbx[1],
        rgbx[2],
        cmyk[0],
        cmyk[1],
        cmyk[2],
        i32[0],
        i32[1],
        i32[2],
        f32[0],
        f32[1],
        f32[2],
    ]
}

// VERIFY: source=reviewed@2026-12-10; matrix=source-reconciled; parity=pending; benchmark=pending
const fn append_avx512f_support(
    support: [ImplementationSupport; 24],
    mode: Mode,
) -> [ImplementationSupport; 37] {
    let mut expanded = [support[0]; 37];
    let mut index = 0;
    while index < 24 {
        expanded[index] = support[index];
        index += 1;
    }
    expanded[24] = ImplementationSupport::cpu(
        OperationId::Convert,
        mode,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 2,
        },
    );
    index = 0;
    while index < AVX512F_TARGETS.len() {
        let target_mode = AVX512F_TARGETS[index];
        expanded[25 + index] = ImplementationSupport::cpu(
            OperationId::Convert,
            mode,
            Architecture::Avx512F,
            AVX512F_AVAILABLE,
            &[Architecture::Avx512F],
            StrategyGuard::ConvertI16Avx512F { target_mode },
        );
        index += 1;
    }
    expanded
}

// VERIFY: source=reviewed@2026-12-10; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) const fn architecture_support(mode: Mode) -> [ImplementationSupport; 37] {
    append_avx512f_support(
        flatten_architecture_support(
            target_architecture_support(mode, Mode::ImageLuma8),
            target_architecture_support(mode, Mode::ImageLumaA8),
            target_architecture_support(mode, Mode::ImageRgb8),
            target_architecture_support(mode, Mode::ImageRgba8),
            target_architecture_support(mode, Mode::ImageRgbx8),
            target_architecture_support(mode, Mode::ImageCmyk8),
            target_architecture_support(mode, Mode::ImageI32),
            target_architecture_support(mode, Mode::ImageF32),
        ),
        mode,
    )
}

/// Converts a native u16 raster; I;16N changes decode byte order, not sample range.
// VERIFY: source=reviewed@2026-12-10; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute_mode(source: &Samples, target: Mode) -> Result<DynamicImage, PilError> {
    if is_luma16_target(target) {
        return execute_i16_target(source, target);
    }
    execute(source, target)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn from_luma8_samples<I>(
    width: u32,
    height: u32,
    target: Mode,
    samples: I,
) -> Result<DynamicImage, PilError>
where
    I: Iterator<Item = u8>,
{
    from_u16_samples(width, height, target, samples.map(u16::from))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn from_u16_samples<I>(
    width: u32,
    height: u32,
    target: Mode,
    samples: I,
) -> Result<DynamicImage, PilError>
where
    I: Iterator<Item = u16>,
{
    let dimensions = CheckedDims::new_allow_empty(width, height, 2)?;
    let expected_samples = dimensions.total_pixels();
    let mut values = Vec::new();
    values
        .try_reserve_exact(expected_samples)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for sample in samples {
        if values.len() == expected_samples {
            return Err(PilError::InternalError(
                "I;16 Convert output exceeded its dimensions".into(),
            ));
        }
        values.push(sample);
    }
    if values.len() != expected_samples {
        return Err(PilError::InternalError(
            "I;16 Convert output did not match its dimensions".into(),
        ));
    }
    from_u16_buffer(width, height, target, values)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn from_u16_buffer(
    width: u32,
    height: u32,
    target: Mode,
    values: Vec<u16>,
) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(width, height, 2)?;
    if values.len() != dimensions.total_pixels() {
        return Err(PilError::InternalError(
            "I;16 Convert output did not match its dimensions".into(),
        ));
    }
    if values.capacity() != 0 {
        crate::compute::record_pipeline_allocation(values.capacity() * std::mem::size_of::<u16>());
    }
    let output = Samples::from_raw(width, height, values)
        .ok_or_else(|| PilError::InternalError("I;16 Convert output shape mismatch".into()))?;
    match target {
        Mode::ImageI16 => Ok(DynamicImage::ImageI16(output)),
        Mode::ImageI16L => Ok(DynamicImage::ImageI16L(output)),
        Mode::ImageI16B => Ok(DynamicImage::ImageI16B(output)),
        Mode::ImageI16N => Ok(DynamicImage::ImageI16N(output)),
        _ => Err(PilError::InternalError(
            "I;16 Convert selected an undeclared target mode".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &Samples,
    target: Mode,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    let (width, height) = source.dimensions();
    let identity_palette =
        crate::compute::pool_cpu::helpers::quantization::identity_grayscale_palette()?;
    match target {
        Mode::ImagePalette8 => {
            let mut indices = try_buffer_with_capacity(source.as_raw().len())?;
            indices.extend(source.as_raw().iter().copied().map(clip));
            let image = GrayImage::from_raw(width, height, indices).ok_or_else(|| {
                PilError::InternalError("I;16 Convert palette output shape mismatch".into())
            })?;
            Ok(super::super::super::ops::PreparedConvertOutput {
                image: DynamicImage::ImagePalette8(image),
                palette: Some(identity_palette),
                palette_alpha: None,
                wrapper_metadata: Some(
                    super::super::super::ops::ConvertWrapperMetadata::PreserveSource,
                ),
            })
        }
        Mode::ImagePaletteAlpha8 => {
            let dimensions = CheckedDims::new_allow_empty(width, height, 2)?;
            let source_len = source.as_raw().len().checked_mul(2).ok_or_else(|| {
                PilError::InternalError("I;16 palette-alpha size overflow".into())
            })?;
            let output_len = dimensions.total_bytes().max(source_len);
            let mut bytes = try_buffer_with_capacity(output_len)?;
            for sample in source.as_raw() {
                bytes.extend_from_slice(&[clip(*sample), u8::MAX]);
            }
            let image = GrayAlphaImage::from_raw(width, height, bytes).ok_or_else(|| {
                PilError::InternalError("I;16 Convert palette-alpha output shape mismatch".into())
            })?;
            Ok(super::super::super::ops::PreparedConvertOutput {
                image: DynamicImage::ImagePaletteAlpha8(image),
                palette: Some(identity_palette),
                palette_alpha: None,
                wrapper_metadata: Some(super::super::super::ops::ConvertWrapperMetadata::ExifOnly),
            })
        }
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// TODO(pillow-rs#3ptb): The SSE2, NEON and Wasm Convert adapters share
// `execute_native_vector`, whose `wide` operations use compile-time target
// features. Verify the selected instruction set on each build profile and
// isolate the kernels if a forced architecture can execute a wider ISA.
// VERIFY: source=reviewed@2026-12-10; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute_native_vector(
    source: &Samples,
    target: Mode,
) -> Result<DynamicImage, PilError> {
    execute_vector(source, target)
}

// Widening I;16 samples to I/F preserves the complete unsigned 16-bit value.
// VERIFY: source=reviewed@2026-12-10; matrix=source-reconciled; allocation=fallible; parity=pending; benchmark=pending
fn execute(source: &Samples, target: Mode) -> Result<DynamicImage, PilError> {
    match target {
        Mode::ImageLuma8 => to_luma(source).map(DynamicImage::ImageLuma8),
        Mode::ImageLumaA8 => to_luma_alpha(source).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => to_rgb(source).map(DynamicImage::ImageRgb8),
        Mode::ImageRgba8 => to_rgba(source).map(DynamicImage::ImageRgba8),
        Mode::ImageRgbx8 => to_rgbx(source).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => to_cmyk(source).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => to_ycbcr(source).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => to_hsv(source).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(source).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(source).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// Distinct I;16 targets reproduce Pillow's modebase-L fallback in one native
// pass: clip to the L range, then widen into the requested u16 carrier.
// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn execute_i16_target(source: &Samples, target: Mode) -> Result<DynamicImage, PilError> {
    // Prepared Convert returns same-mode identity before this helper.
    let mut values = try_buffer_with_capacity(source.as_raw().len())?;
    values.extend(
        source
            .as_raw()
            .iter()
            .copied()
            .map(|sample| u16::from(clip(sample))),
    );
    let samples = Samples::from_raw(source.width(), source.height(), values)
        .ok_or_else(|| PilError::InternalError("I;16 Convert output shape mismatch".into()))?;
    match target {
        Mode::ImageI16 => Ok(DynamicImage::ImageI16(samples)),
        Mode::ImageI16L => Ok(DynamicImage::ImageI16L(samples)),
        Mode::ImageI16B => Ok(DynamicImage::ImageI16B(samples)),
        Mode::ImageI16N => Ok(DynamicImage::ImageI16N(samples)),
        _ => Err(PilError::InternalError(
            "I;16 Convert selected an undeclared target mode".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) const fn is_luma16_target(target: Mode) -> bool {
    matches!(
        target,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
    )
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn execute_vector(source: &Samples, target: Mode) -> Result<DynamicImage, PilError> {
    let target_channels = vector_target_channels(target)?;
    let source_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    if source.as_raw().len() != source_dims.total_pixels() {
        return Err(PilError::InternalError(
            "I;16 Convert source storage did not match its dimensions".into(),
        ));
    }
    let output_dims =
        CheckedDims::new_allow_empty(source.width(), source.height(), target_channels)?;
    let mut output = try_buffer_with_capacity(output_dims.total_bytes())?;
    let mut vector_blocks = 0u64;
    for start in (0..source_dims.total_pixels()).step_by(8) {
        let active = (source_dims.total_pixels() - start).min(8);
        let lanes =
            std::array::from_fn(|lane| source.as_raw().get(start + lane).copied().unwrap_or(0));
        let samples = u16x8::new(lanes);
        append_target_samples(target, samples, active, &mut output);
        vector_blocks = vector_blocks.saturating_add(1);
    }
    finish_vector(
        source,
        target,
        output,
        output_dims.total_bytes(),
        vector_blocks,
    )
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn vector_target_channels(target: Mode) -> Result<u8, PilError> {
    match target {
        Mode::ImageLuma8 => Ok(1),
        Mode::ImageLumaA8 => Ok(2),
        Mode::ImageRgb8 => Ok(3),
        Mode::ImageRgba8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageI32
        | Mode::ImageF32 => Ok(4),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn append_target_samples(target: Mode, samples: u16x8, active: usize, output: &mut Vec<u8>) {
    if target == Mode::ImageI32 {
        for value in samples.to_array().into_iter().take(active) {
            output.extend_from_slice(&i32::from(value).to_le_bytes());
        }
    } else if target == Mode::ImageF32 {
        append_float_samples(samples, active, output);
    } else {
        let clipped = samples
            .simd_gt(u16x8::splat(u16::from(u8::MAX)))
            .select(u16x8::splat(u16::from(u8::MAX)), samples)
            .to_array()
            .map(|value| value as u8);
        append_clipped_samples(target, clipped, active, output);
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn append_float_samples(samples: u16x8, active: usize, output: &mut Vec<u8>) {
    let samples = u32x8::from(samples);
    let mut bits = u32x8::splat(0);
    for exponent in 0..16u32 {
        let base = 1u32 << exponent;
        let range = samples.simd_ge(u32x8::splat(base)) & samples.simd_lt(u32x8::splat(base << 1));
        let mantissa = (samples - u32x8::splat(base)) << (23 - exponent);
        let encoded = u32x8::splat((exponent + 127) << 23) | mantissa;
        bits = range.select(encoded, bits);
    }
    append_f32_bytes(bits.to_array().map(f32::from_bits), active, output);
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn append_f32_bytes(values: [f32; 8], active: usize, output: &mut Vec<u8>) {
    for value in values.into_iter().take(active) {
        output.extend_from_slice(&value.to_le_bytes());
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn append_clipped_samples(target: Mode, samples: [u8; 8], active: usize, output: &mut Vec<u8>) {
    for sample in samples.into_iter().take(active) {
        match target {
            Mode::ImageLuma8 => output.push(sample),
            Mode::ImageLumaA8 => output.extend_from_slice(&[sample, u8::MAX]),
            Mode::ImageRgb8 => output.extend_from_slice(&[sample, sample, sample]),
            Mode::ImageRgba8 => output.extend_from_slice(&[sample, sample, sample, u8::MAX]),
            Mode::ImageRgbx8 => output.extend_from_slice(&[sample, sample, sample, u8::MAX]),
            Mode::ImageCmyk8 => output.extend_from_slice(&[0, 0, 0, u8::MAX.wrapping_sub(sample)]),
            _ => unreachable!("target was classified before writing native u16 samples"),
        }
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn finish_vector(
    source: &Samples,
    target: Mode,
    output: Vec<u8>,
    expected_bytes: usize,
    vector_blocks: u64,
) -> Result<DynamicImage, PilError> {
    if output.len() != expected_bytes {
        return Err(PilError::InternalError(
            "I;16 Convert output shape mismatch".into(),
        ));
    }
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
    } else {
        crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
        crate::compute::record_pipeline_operation_scalar_tail(0);
        crate::compute::record_pipeline_operation_path("vector");
    }
    if output.capacity() != 0 {
        crate::compute::record_pipeline_allocation(output.capacity());
    }
    let image =
        match target {
            Mode::ImageLuma8 => GrayImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageLuma8),
            Mode::ImageLumaA8 => GrayAlphaImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageLumaA8),
            Mode::ImageRgb8 => RgbImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageRgb8),
            Mode::ImageRgba8 => RgbaImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageRgba8),
            Mode::ImageRgbx8 => RgbaImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageRgbx8),
            Mode::ImageCmyk8 => RgbaImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageCmyk8),
            Mode::ImageI32 => RgbaImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageI32),
            Mode::ImageF32 => RgbaImage::from_raw(source.width(), source.height(), output)
                .map(DynamicImage::ImageF32),
            _ => None,
        };
    image.ok_or_else(|| PilError::InternalError("I;16 Convert output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_luma(source: &Samples) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Luma([clip(pixel[0])]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_luma_alpha(source: &Samples) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = LumaA([clip(pixel[0]), u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_rgb(source: &Samples) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let sample = clip(pixel[0]);
        *destination = Rgb([sample, sample, sample]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_rgba(source: &Samples) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let sample = clip(pixel[0]);
        *destination = Rgba([sample, sample, sample, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_rgbx(source: &Samples) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let sample = clip(pixel[0]);
        *destination = Rgba([sample, sample, sample, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_cmyk(source: &Samples) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([0, 0, 0, u8::MAX.wrapping_sub(clip(pixel[0]))]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_ycbcr(source: &Samples) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb([clip(pixel[0]), 128, 128]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_hsv(source: &Samples) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb([0, 0, clip(pixel[0])]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_i32(source: &Samples) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba(i32::from(pixel[0]).to_le_bytes());
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
fn to_f32(source: &Samples) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba(f32::from(pixel[0]).to_le_bytes());
    }
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
#[inline]
pub(crate) fn clip(sample: u16) -> u8 {
    sample.min(u16::from(u8::MAX)) as u8
}
