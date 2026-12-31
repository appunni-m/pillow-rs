//! AVX-512F threshold for explicit no-dither F-to-One conversion.

#![allow(unsafe_code)] // Selected only through the exact-mode AVX-512F strategy.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, GrayImage, Mode, RgbImage, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = dims.total_pixels();
    let samples = source.as_raw();
    if samples.len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "F-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(&selection, Mode::ImageF32, 4)?;
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let mut output =
        CheckedDims::new_allow_empty(source.width(), source.height(), 1)?.try_alloc_buffer()?;
    // SAFETY: admission validates exact F storage; each iteration reads sixteen f32 samples.
    unsafe { threshold_blocks(samples, &mut output, vector_pixels) };
    for (destination, sample) in output[vector_pixels..]
        .iter_mut()
        .zip(source.pixels().skip(vector_pixels))
    {
        let value = f32::from_le_bytes(sample.0);
        *destination = if value >= 128.0 { u8::MAX } else { 0 };
    }
    binary::record_execution(
        vector_pixels / binary::PIXELS_PER_BLOCK,
        pixels - vector_pixels,
    );
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("F-to-One output shape mismatch".into()))
}

/// Executes F byte projection for exact L or P Convert targets.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_byte_projection(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_byte_projection_selection(target, &selection)?;
    let path = match target {
        Mode::ImageLuma8 => "avx512f-f32-convert-to-luma",
        Mode::ImagePalette8 => "avx512f-f32-convert-to-palette",
        _ => unreachable!("byte projection strategy admitted another target"),
    };
    // SAFETY: the exact target strategy guard validates AVX-512F support.
    let output = unsafe {
        crate::compute::pool_cpu::ops::grayscale::f32::avx512f::grayscale_impl::execute_with_path(
            source, path,
        )
    }?;
    match target {
        Mode::ImageLuma8 => Ok(DynamicImage::ImageLuma8(output)),
        Mode::ImagePalette8 => Ok(DynamicImage::ImagePalette8(output)),
        _ => unreachable!("byte projection strategy admitted another target"),
    }
}

/// Executes F-to-RGB-family AVX-512F conversion with native three-byte output.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_three_byte(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_three_byte_selection(target, &selection)?;
    let source_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != source_dims.total_bytes() {
        return Err(PilError::InternalError(
            "F-to-RGB-family AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let pixels = source_dims.total_pixels();
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    let output_bytes = output.as_mut();
    for pixel_offset in (0..vector_pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: admission checked host AVX-512F support; this loop covers
        // full blocks inside the checked source extent.
        let samples = unsafe { clamped_byte_samples(source.as_raw(), pixel_offset) };
        let mut lanes = [0i32; binary::PIXELS_PER_BLOCK];
        // SAFETY: the stack array covers all sixteen widened byte samples.
        unsafe { arch::_mm512_storeu_si512(lanes.as_mut_ptr().cast(), samples) };
        for (lane, sample) in lanes.into_iter().enumerate() {
            write_three_byte_sample(sample as u8, output_bytes, pixel_offset + lane, target);
        }
    }
    for pixel in vector_pixels..pixels {
        let source_offset = pixel * 4;
        let value = f32::from_le_bytes([
            source.as_raw()[source_offset],
            source.as_raw()[source_offset + 1],
            source.as_raw()[source_offset + 2],
            source.as_raw()[source_offset + 3],
        ]);
        write_three_byte_sample(byte_sample(value), output_bytes, pixel, target);
    }
    let path = match target {
        Mode::ImageRgb8 => "avx512f-f32-to-rgb",
        Mode::ImageYCbCr8 => "avx512f-f32-to-ycbcr",
        Mode::ImageHsv8 => "avx512f-f32-to-hsv",
        _ => unreachable!("three-byte strategy received another target"),
    };
    crate::compute::record_pipeline_operation_path(path);
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / binary::PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    Ok(match target {
        Mode::ImageRgb8 => DynamicImage::ImageRgb8(output),
        Mode::ImageYCbCr8 => DynamicImage::ImageYCbCr8(output),
        Mode::ImageHsv8 => DynamicImage::ImageHsv8(output),
        _ => unreachable!("three-byte strategy received another target"),
    })
}

/// Converts F samples to grayscale RGB bytes and gathers their exact LAB values.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_lab(
    source: &RgbaImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_lab_selection(&selection)?;
    let source_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != source_dims.total_bytes() || source_dims.total_pixels() < 16 {
        return Err(PilError::InternalError(
            "F-to-LAB AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    let pixels = source_dims.total_pixels();
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let words = crate::compute::pool_cpu::ops::color::helpers::lab_kernel::grayscale_lab_words();
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    let output_bytes = output.as_mut();
    for pixel_offset in (0..vector_pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: the checked source extent contains a complete 16-sample block.
        let gray = unsafe { clamped_byte_samples(source.as_raw(), pixel_offset) };
        // SAFETY: each clamped lane is in 0..=255, within the fixed table.
        let packed_lab = unsafe { arch::_mm512_i32gather_epi32(gray, words.as_ptr(), 4) };
        let mut lanes = [0i32; binary::PIXELS_PER_BLOCK];
        // SAFETY: the stack array covers all sixteen gathered dword lanes.
        unsafe { arch::_mm512_storeu_si512(lanes.as_mut_ptr().cast(), packed_lab) };
        for (lane, word) in lanes.into_iter().enumerate() {
            write_lab_word(output_bytes, pixel_offset + lane, word as u32);
        }
    }
    for pixel in vector_pixels..pixels {
        let offset = pixel * 4;
        let value = f32::from_le_bytes([
            source.as_raw()[offset],
            source.as_raw()[offset + 1],
            source.as_raw()[offset + 2],
            source.as_raw()[offset + 3],
        ]);
        let lab =
            crate::compute::pool_cpu::ops::color::helpers::lab_kernel::convert_grayscale_pixel(
                byte_sample(value),
            );
        output_bytes[pixel * 3..pixel * 3 + 3].copy_from_slice(&lab);
    }
    crate::compute::record_pipeline_operation_path("avx512f-f32-to-lab");
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / binary::PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    Ok(DynamicImage::ImageLab8(output))
}

/// Executes F-to-four-byte AVX-512F conversions for declared exact targets.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_four_byte(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_four_byte_selection(target, &selection)?;
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "F-to-four-byte AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let pixels = dims.total_pixels();
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    let output_bytes = output.as_mut();
    match target {
        Mode::ImageI32 => {
            // SAFETY: the prepared exact-target strategy validates AVX-512F;
            // checked dimensions provide each full source and output block.
            unsafe { convert_i32_blocks(source.as_raw(), output_bytes, vector_pixels) };
        }
        Mode::ImageCmyk8 => {
            // SAFETY: the prepared exact-target strategy validates AVX-512F;
            // checked dimensions provide each full source and output block.
            unsafe {
                convert_four_byte_blocks::<true>(source.as_raw(), output_bytes, vector_pixels)
            };
        }
        Mode::ImageRgba8 | Mode::ImageRgbx8 => {
            // SAFETY: the prepared exact-target strategy validates AVX-512F;
            // checked dimensions provide each full source and output block.
            unsafe {
                convert_four_byte_blocks::<false>(source.as_raw(), output_bytes, vector_pixels)
            };
        }
        _ => unreachable!("four-byte strategy validation admitted another target"),
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), output_bytes, pixel, target);
    }
    let path = match target {
        Mode::ImageCmyk8 => "avx512f-f32-to-cmyk",
        Mode::ImageI32 => "avx512f-f32-to-i32",
        Mode::ImageRgba8 => "avx512f-f32-to-rgba",
        Mode::ImageRgbx8 => "avx512f-f32-to-rgbx",
        _ => unreachable!("four-byte strategy validation admitted another target"),
    };
    crate::compute::record_pipeline_operation_path(path);
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / binary::PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    let image = match target {
        Mode::ImageCmyk8 => DynamicImage::ImageCmyk8(output),
        Mode::ImageI32 => DynamicImage::ImageI32(output),
        Mode::ImageRgba8 => DynamicImage::ImageRgba8(output),
        Mode::ImageRgbx8 => DynamicImage::ImageRgbx8(output),
        _ => unreachable!("four-byte strategy validation admitted another target"),
    };
    Ok(image)
}

/// Executes F-to-LA/PA and F-to-I;16 AVX-512F conversions for exact targets.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_packed16(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_packed16_selection(target, &selection)?;
    let source_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != source_dims.total_bytes() {
        return Err(PilError::InternalError(
            "F-to-packed16 AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let pixels = source_dims.total_pixels();
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    match target {
        Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8 => {
            let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
            // SAFETY: validation confirms AVX-512F and exact source storage;
            // `vector_pixels` is a full-block prefix within both allocations.
            unsafe { convert_luma_alpha_blocks(source.as_raw(), output.as_mut(), vector_pixels) };
            for pixel in vector_pixels..pixels {
                let source_offset = pixel * 4;
                let value = f32::from_le_bytes([
                    source.as_raw()[source_offset],
                    source.as_raw()[source_offset + 1],
                    source.as_raw()[source_offset + 2],
                    source.as_raw()[source_offset + 3],
                ]);
                output.as_mut()[pixel * 2..pixel * 2 + 2]
                    .copy_from_slice(&[byte_sample(value), u8::MAX]);
            }
            let path = match target {
                Mode::ImageLumaA8 => "avx512f-f32-to-luma-alpha",
                Mode::ImagePaletteAlpha8 => "avx512f-f32-to-palette-alpha",
                _ => unreachable!("packed16 LA kernel received another target"),
            };
            record_packed16(path, pixels, vector_pixels);
            let image = match target {
                Mode::ImageLumaA8 => DynamicImage::ImageLumaA8(output),
                Mode::ImagePaletteAlpha8 => DynamicImage::ImagePaletteAlpha8(output),
                _ => unreachable!("packed16 LA kernel received another target"),
            };
            Ok(image)
        }
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            let output_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
            let mut samples = crate::compute::pool_cpu::helpers::allocation::try_filled_buffer(
                output_dims.total_pixels(),
                0_u16,
            )?;
            // SAFETY: validation confirms AVX-512F and exact source storage;
            // CheckedDims sized the output and `vector_pixels` is a full-block prefix.
            unsafe { convert_i16_blocks(source.as_raw(), samples.as_mut_ptr(), vector_pixels) };
            for (pixel, sample) in samples.iter_mut().enumerate().skip(vector_pixels) {
                let source_offset = pixel * 4;
                let value = f32::from_le_bytes([
                    source.as_raw()[source_offset],
                    source.as_raw()[source_offset + 1],
                    source.as_raw()[source_offset + 2],
                    source.as_raw()[source_offset + 3],
                ]);
                *sample = u16::from(byte_sample(value));
            }
            record_packed16("avx512f-f32-to-i16", pixels, vector_pixels);
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_u16_buffer(
                source.width(),
                source.height(),
                target,
                samples,
            )
        }
        _ => unreachable!("packed16 strategy validation admitted another target"),
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_four_byte_selection(
    target: Mode,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    if !matches!(
        target,
        Mode::ImageCmyk8 | Mode::ImageI32 | Mode::ImageRgba8 | Mode::ImageRgbx8
    ) || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageF32
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertFourByteAvx512F {
                target_mode: target,
                source_bytes_per_pixel: 4,
            })
    {
        return Err(PilError::InternalError(
            "F-to-four-byte conversion received an ineligible AVX-512F strategy".into(),
        ));
    }
    require_avx512f(selection)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_byte_projection_selection(
    target: Mode,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    if !matches!(target, Mode::ImageLuma8 | Mode::ImagePalette8)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageF32
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertF32ByteProjectionAvx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "F byte projection received an ineligible AVX-512F strategy".into(),
        ));
    }
    require_avx512f(selection)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_three_byte_selection(
    target: Mode,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    if !matches!(
        target,
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageHsv8
    ) || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageF32
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertF32ByteProjectionAvx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "F-to-three-byte conversion received an ineligible AVX-512F strategy".into(),
        ));
    }
    require_avx512f(selection)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_lab_selection(selection: &StrategySelection) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageF32
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard != StrategyGuard::ConvertF32LabAvx512F
    {
        return Err(PilError::InternalError(
            "F-to-LAB received an ineligible AVX-512F strategy".into(),
        ));
    }
    require_avx512f(selection)
}

/// Confirms the captured strategy admits the AVX-512F kernel.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn require_avx512f(selection: &StrategySelection) -> Result<(), PilError> {
    if !selection.selects_available_architecture(Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "F Convert AVX-512F strategy is unavailable on this CPU".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn write_lab_word(output: &mut [u8], pixel: usize, word: u32) {
    let offset = pixel * 3;
    output[offset..offset + 3].copy_from_slice(&[
        word as u8,
        (word >> 8) as u8,
        (word >> 16) as u8,
    ]);
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_packed16_selection(
    target: Mode,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    if !matches!(
        target,
        Mode::ImageI16
            | Mode::ImageI16L
            | Mode::ImageI16B
            | Mode::ImageI16N
            | Mode::ImageLumaA8
            | Mode::ImagePaletteAlpha8
    ) || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageF32
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertF32Packed16Avx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "F-to-packed16 conversion received an ineligible AVX-512F strategy".into(),
        ));
    }
    require_avx512f(selection)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn record_packed16(path: &'static str, pixels: usize, vector_pixels: usize) {
    crate::compute::record_pipeline_operation_path(path);
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / binary::PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
}

/// Writes the exact scalar formula for each F-mode four-byte target.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize, target: Mode) {
    let source_offset = pixel * 4;
    let output_offset = source_offset;
    let value = f32::from_le_bytes([
        source[source_offset],
        source[source_offset + 1],
        source[source_offset + 2],
        source[source_offset + 3],
    ]);
    match target {
        Mode::ImageI32 => {
            output[output_offset..output_offset + 4].copy_from_slice(&(value as i32).to_le_bytes())
        }
        Mode::ImageCmyk8 => {
            output[output_offset..output_offset + 4].copy_from_slice(&[
                0,
                0,
                0,
                u8::MAX.wrapping_sub(byte_sample(value)),
            ]);
        }
        Mode::ImageRgba8 | Mode::ImageRgbx8 => {
            let sample = byte_sample(value);
            output[output_offset..output_offset + 4].copy_from_slice(&[
                sample,
                sample,
                sample,
                u8::MAX,
            ]);
        }
        _ => unreachable!("scalar F four-byte conversion received another target"),
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn write_three_byte_sample(sample: u8, output: &mut [u8], pixel: usize, target: Mode) {
    let offset = pixel * 3;
    let lanes = match target {
        Mode::ImageRgb8 => [sample, sample, sample],
        Mode::ImageYCbCr8 => [sample, 128, 128],
        Mode::ImageHsv8 => [0, 0, sample],
        _ => unreachable!("three-byte output received another target"),
    };
    output[offset..offset + 3].copy_from_slice(&lanes);
}

/// Converts one complete F block to a clamped byte in each 32-bit lane.
///
/// # Safety
/// AVX-512F must be available and sixteen complete little-endian F samples
/// must be readable beginning at `pixel_offset`.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn clamped_byte_samples(source: &[u8], pixel_offset: usize) -> arch::__m512i {
    // SAFETY: callers pass a complete checked sixteen-pixel block.
    unsafe {
        let values = arch::_mm512_loadu_ps(source.as_ptr().add(pixel_offset * 4).cast());
        let nan = arch::_mm512_cmp_ps_mask(values, values, arch::_CMP_UNORD_Q);
        // NO_PILLOW_SUPPORT: Rust's F-to-byte conversion maps NaN to zero;
        // Pillow does not define a portable result for that input.
        let finite = arch::_mm512_mask_mov_ps(values, nan, arch::_mm512_setzero_ps());
        let clamped = arch::_mm512_min_ps(
            arch::_mm512_max_ps(finite, arch::_mm512_setzero_ps()),
            arch::_mm512_set1_ps(255.0),
        );
        arch::_mm512_cvttps_epi32(clamped)
    }
}

/// Converts complete F blocks to RGBA/RGBX gray bytes or CMYK gray K bytes.
///
/// # Safety
/// AVX-512F must be available; `pixels` must be a multiple of sixteen and
/// both slices must cover four bytes per pixel.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_four_byte_blocks<const CMYK: bool>(
    source: &[u8],
    output: &mut [u8],
    pixels: usize,
) {
    for pixel_offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers sixteen complete checked pixels.
        let samples = unsafe { clamped_byte_samples(source, pixel_offset) };
        let packed = if CMYK {
            let key = arch::_mm512_sub_epi32(arch::_mm512_set1_epi32(255), samples);
            arch::_mm512_slli_epi32::<24>(key)
        } else {
            arch::_mm512_or_si512(
                arch::_mm512_or_si512(samples, arch::_mm512_slli_epi32::<8>(samples)),
                arch::_mm512_or_si512(
                    arch::_mm512_slli_epi32::<16>(samples),
                    arch::_mm512_set1_epi32(0xff00_0000u32 as i32),
                ),
            )
        };
        // SAFETY: each block writes sixteen complete four-byte pixels.
        unsafe {
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(pixel_offset * 4).cast(), packed);
        }
    }
}

/// Converts complete F blocks to LA/PA samples with opaque alpha.
///
/// # Safety
/// AVX-512F must be available; `pixels` must be a multiple of sixteen and
/// the slices must cover four source and two output bytes per pixel.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_luma_alpha_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    for pixel_offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers sixteen complete checked pixels.
        let samples = unsafe { clamped_byte_samples(source, pixel_offset) };
        let packed = arch::_mm512_or_si512(samples, arch::_mm512_set1_epi32(0xff00));
        // SAFETY: narrowing sixteen dwords writes sixteen complete u16 pairs.
        unsafe {
            let pairs = arch::_mm512_cvtepi32_epi16(packed);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(pixel_offset * 2).cast(), pairs);
        }
    }
}

/// Converts complete F blocks to typed native u16 projections.
///
/// # Safety
/// AVX-512F must be available; `pixels` must be a multiple of sixteen and
/// `output` must point to at least `pixels` initialized u16 samples.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_i16_blocks(source: &[u8], output: *mut u16, pixels: usize) {
    for pixel_offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers sixteen complete checked pixels.
        let samples = unsafe { clamped_byte_samples(source, pixel_offset) };
        // SAFETY: AVX-512F narrows sixteen dwords to sixteen writable u16 values.
        unsafe {
            let packed = arch::_mm512_cvtepi32_epi16(samples);
            arch::_mm256_storeu_si256(output.add(pixel_offset).cast(), packed);
        }
    }
}

/// Converts complete F blocks to Rust's saturating i32 cast result.
///
/// # Safety
/// AVX-512F must be available; `pixels` must be a multiple of sixteen and
/// both slices must cover four bytes per pixel.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_i32_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let lower = arch::_mm512_set1_ps(i32::MIN as f32);
    let upper = arch::_mm512_set1_ps(2_147_483_520.0);
    for pixel_offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers sixteen complete checked pixels.
        unsafe {
            let values = arch::_mm512_loadu_ps(source.as_ptr().add(pixel_offset * 4).cast());
            let nan = arch::_mm512_cmp_ps_mask(values, values, arch::_CMP_UNORD_Q);
            // NO_PILLOW_SUPPORT: preserve Rust's cast contract for NaN and
            // out-of-range F samples (zero for NaN, saturation otherwise).
            let finite = arch::_mm512_mask_mov_ps(values, nan, arch::_mm512_setzero_ps());
            let below = arch::_mm512_cmp_ps_mask(finite, lower, arch::_CMP_LT_OQ);
            let above = arch::_mm512_cmp_ps_mask(finite, upper, arch::_CMP_GT_OQ);
            let bounded = arch::_mm512_min_ps(arch::_mm512_max_ps(finite, lower), upper);
            let integers = arch::_mm512_cvttps_epi32(bounded);
            let integers =
                arch::_mm512_mask_mov_epi32(integers, below, arch::_mm512_set1_epi32(i32::MIN));
            let integers =
                arch::_mm512_mask_mov_epi32(integers, above, arch::_mm512_set1_epi32(i32::MAX));
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(pixel_offset * 4).cast(), integers);
        }
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline]
fn byte_sample(value: f32) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let cutoff = arch::_mm512_set1_ps(128.0);
    for offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each loop iteration reads sixteen little-endian F samples and writes sixteen bytes.
        unsafe {
            let packed = arch::_mm512_loadu_si512(source.as_ptr().add(offset * 4).cast());
            let samples = arch::_mm512_castsi512_ps(packed);
            let mask = arch::_mm512_cmp_ps_mask(samples, cutoff, arch::_CMP_GE_OQ);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}
