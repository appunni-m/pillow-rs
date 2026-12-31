//! AVX-512F YCbCr conversions to packed RGB, HSV, luma, and numeric samples.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by the prepared AVX-512F strategy"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::color::helpers::convert::pixel;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode, RgbImage, RgbaImage};

const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    match target {
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            execute_i16(source, target)
        }
        Mode::ImageLaPremultiplied8 => execute_luma_alpha(source),
        Mode::ImageI32 => execute_i32(source),
        Mode::ImageF32 => execute_f32(source),
        _ => Err(PilError::InternalError(
            "YCbCr numeric strategy received an undeclared target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    let expected_guard = match target {
        Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLaPremultiplied8 => StrategyGuard::ConvertRgb24Avx512F {
            target_mode: target,
        },
        Mode::ImageI32 | Mode::ImageF32 => StrategyGuard::ConvertFourByteAvx512F {
            target_mode: target,
            source_bytes_per_pixel: 3,
        },
        _ => {
            return Err(PilError::InternalError(
                "YCbCr numeric strategy received an undeclared target".into(),
            ));
        }
    };
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageYCbCr8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard != expected_guard
    {
        return Err(PilError::InternalError(
            "YCbCr numeric Convert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_i16(source: &RgbImage, target: Mode) -> Result<DynamicImage, PilError> {
    let input = checked_source(source)?;
    let pixels = input.total_pixels();
    let mut output = try_buffer_with_capacity(pixels)?;
    output.resize(pixels, 0u16);
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    // SAFETY: source storage and complete 48-byte blocks are checked above;
    // AVX-512F is the selected architecture for this prepared strategy.
    unsafe { i16_blocks(source.as_raw(), &mut output, blocks) };
    for block in 0..blocks {
        let pixel_index = block * PIXELS_PER_BLOCK + PIXELS_PER_BLOCK - 1;
        output[pixel_index] = scalar_luma(source.as_raw(), pixel_index);
    }
    for pixel_index in vector_pixels..pixels {
        output[pixel_index] = scalar_luma(source.as_raw(), pixel_index);
    }
    record_execution(blocks, blocks + pixels - vector_pixels);
    crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_u16_buffer(
        source.width(),
        source.height(),
        target,
        output,
    )
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_luma_alpha(source: &RgbImage) -> Result<DynamicImage, PilError> {
    let input = checked_source(source)?;
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let pixels = input.total_pixels();
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    let mut output = dimensions.try_alloc_buffer()?;
    // SAFETY: source storage and complete 48-byte blocks are checked above;
    // AVX-512F is the selected architecture for this prepared strategy.
    unsafe { luma_alpha_blocks(source.as_raw(), &mut output, blocks) };
    for pixel_index in vector_pixels..pixels {
        store_luma_alpha(
            &mut output[pixel_index * 2..],
            scalar_luma(source.as_raw(), pixel_index),
        );
    }
    record_execution(blocks, blocks + pixels - vector_pixels);
    let image = GrayAlphaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("YCbCr La output shape mismatch".into()))?;
    Ok(DynamicImage::ImageLaPremultiplied8(image))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_i32(source: &RgbImage) -> Result<DynamicImage, PilError> {
    let input = checked_source(source)?;
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = input.total_pixels();
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: source storage and complete 48-byte blocks are checked above;
    // AVX-512F is the selected architecture for this prepared strategy.
    unsafe { i32_blocks(source.as_raw(), &mut output, blocks) };
    for block in 0..blocks {
        let pixel_index = block * PIXELS_PER_BLOCK + PIXELS_PER_BLOCK - 1;
        write_i32_scalar(source.as_raw(), &mut output, pixel_index);
    }
    for pixel_index in vector_pixels..pixels {
        write_i32_scalar(source.as_raw(), &mut output, pixel_index);
    }
    record_execution(blocks, blocks + pixels - vector_pixels);
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("YCbCr numeric output shape mismatch".into()))?;
    Ok(DynamicImage::ImageI32(image))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_f32(source: &RgbImage) -> Result<DynamicImage, PilError> {
    let input = checked_source(source)?;
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = input.total_pixels();
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: source storage and complete 48-byte blocks are checked above;
    // AVX-512F is the selected architecture for this prepared strategy.
    unsafe { f32_blocks(source.as_raw(), &mut output, blocks) };
    for block in 0..blocks {
        let pixel_index = block * PIXELS_PER_BLOCK + PIXELS_PER_BLOCK - 1;
        write_f32_scalar(source.as_raw(), &mut output, pixel_index);
    }
    for pixel_index in vector_pixels..pixels {
        write_f32_scalar(source.as_raw(), &mut output, pixel_index);
    }
    record_execution(blocks, blocks + pixels - vector_pixels);
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("YCbCr numeric output shape mismatch".into()))?;
    Ok(DynamicImage::ImageF32(image))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn checked_source(source: &RgbImage) -> Result<CheckedDims, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != dimensions.total_bytes() || dimensions.total_pixels() < 16 {
        return Err(PilError::InternalError(
            "YCbCr AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    Ok(dimensions)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn scalar_luma(source: &[u8], pixel_index: usize) -> u16 {
    let offset = pixel_index * 3;
    let [red, green, blue] =
        crate::color::ycbcr_pixel_to_rgb(source[offset], source[offset + 1], source[offset + 2]);
    u16::from(crate::color::rgb_to_luma_u8(red, green, blue))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn write_i32_scalar(source: &[u8], output: &mut [u8], pixel_index: usize) {
    let [red, green, blue] = scalar_rgb(source, pixel_index);
    let sample = pixel::scalar_i32_rgb(red, green, blue);
    output[pixel_index * 4..pixel_index * 4 + 4].copy_from_slice(&sample);
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn write_f32_scalar(source: &[u8], output: &mut [u8], pixel_index: usize) {
    let [red, green, blue] = scalar_rgb(source, pixel_index);
    let sample = pixel::scalar_f32_rgb(red, green, blue);
    output[pixel_index * 4..pixel_index * 4 + 4].copy_from_slice(&sample);
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
fn scalar_rgb(source: &[u8], pixel_index: usize) -> [u8; 3] {
    let offset = pixel_index * 3;
    crate::color::ycbcr_pixel_to_rgb(source[offset], source[offset + 1], source[offset + 2])
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn store_luma_alpha(destination: &mut [u8], luma: u16) {
    destination[0] = luma as u8;
    destination[1] = u8::MAX;
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn record_execution(vector_blocks: usize, scalar_pixels: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_pixels as u64);
}

/// Converts fifteen gathered YCbCr pixels into u16 luma samples per block.
///
/// # Safety
/// AVX-512F must be available. Every source block contains 48 readable bytes;
/// sixteen output samples must be reserved per block.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn i16_blocks(source: &[u8], output: &mut [u16], blocks: usize) {
    let (offsets, byte_mask) = unsafe { gather_constants() };
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller validates each full 48-byte input block and
        // reserves sixteen u16 samples; active gather lanes stop at byte 45.
        unsafe {
            let luma = ycbcr_luma_lanes(source, pixel_offset * 3, offsets, byte_mask);
            let packed = arch::_mm512_cvtepi32_epi16(luma);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(pixel_offset).cast(), packed);
        }
    }
}

/// Converts fifteen gathered YCbCr pixels to La with opaque alpha per block.
///
/// # Safety
/// AVX-512F must be available. Every source block contains 48 readable bytes;
/// sixteen two-byte destination pixels must be reserved per block.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn luma_alpha_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    let (offsets, byte_mask) = unsafe { gather_constants() };
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        let mut luma_lanes = [0i32; PIXELS_PER_BLOCK];
        // SAFETY: the caller validates each full 48-byte input block;
        // active gather lanes stop at byte 45 and output has sixteen pixels.
        unsafe {
            let luma = ycbcr_luma_lanes(source, pixel_offset * 3, offsets, byte_mask);
            arch::_mm512_storeu_si512(luma_lanes.as_mut_ptr().cast(), luma);
        }
        for lane in 0..PIXELS_PER_BLOCK - 1 {
            store_luma_alpha(
                &mut output[(pixel_offset + lane) * 2..],
                luma_lanes[lane] as u16,
            );
        }
        let last_pixel = pixel_offset + PIXELS_PER_BLOCK - 1;
        store_luma_alpha(
            &mut output[last_pixel * 2..],
            scalar_luma(source, last_pixel),
        );
    }
}

/// Converts fifteen gathered YCbCr pixels to I samples per block.
///
/// # Safety
/// AVX-512F must be available. Every source block contains 48 readable bytes;
/// sixteen four-byte destination samples must be reserved per block.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn i32_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    let (offsets, byte_mask) = unsafe { gather_constants() };
    let red_weight = arch::_mm512_set1_epi32(19_595);
    let green_weight = arch::_mm512_set1_epi32(38_470);
    let blue_weight = arch::_mm512_set1_epi32(7_471);
    let rounding = arch::_mm512_set1_epi32(32_768);
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller validates each full 48-byte input block; masked
        // gather lane 15 is reserved for the scalar path.
        let (red, green, blue) = unsafe {
            super::convert_impl::ycbcr_rgb_lanes(source, pixel_offset * 3, offsets, byte_mask)
        };
        let destination = unsafe { output.as_mut_ptr().add(pixel_offset * 4) };
        let weighted = arch::_mm512_add_epi32(
            arch::_mm512_add_epi32(
                arch::_mm512_mullo_epi32(red, red_weight),
                arch::_mm512_mullo_epi32(green, green_weight),
            ),
            arch::_mm512_add_epi32(arch::_mm512_mullo_epi32(blue, blue_weight), rounding),
        );
        let luma = arch::_mm512_srai_epi32::<16>(weighted);
        // SAFETY: sixteen i32 lanes fit the checked 64-byte output block.
        unsafe { arch::_mm512_storeu_si512(destination.cast(), luma) };
    }
}

/// Converts fifteen gathered YCbCr pixels to Pillow's weighted F samples.
///
/// # Safety
/// AVX-512F must be available. Every source block contains 48 readable bytes;
/// sixteen four-byte destination samples must be reserved per block.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn f32_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    let (offsets, byte_mask) = unsafe { gather_constants() };
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let divisor = arch::_mm512_set1_ps(1000.0);
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller validates each full 48-byte input block; masked
        // gather lane 15 is reserved for the scalar path.
        let (red, green, blue) = unsafe {
            super::convert_impl::ycbcr_rgb_lanes(source, pixel_offset * 3, offsets, byte_mask)
        };
        let weighted = arch::_mm512_add_epi32(
            arch::_mm512_add_epi32(
                arch::_mm512_mullo_epi32(red, red_weight),
                arch::_mm512_mullo_epi32(green, green_weight),
            ),
            arch::_mm512_mullo_epi32(blue, blue_weight),
        );
        let values = arch::_mm512_div_ps(arch::_mm512_cvtepi32_ps(weighted), divisor);
        let destination = unsafe { output.as_mut_ptr().add(pixel_offset * 4) };
        // SAFETY: sixteen f32 lanes fit the checked 64-byte output block.
        unsafe { arch::_mm512_storeu_ps(destination.cast(), values) };
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn ycbcr_luma_lanes(
    source: &[u8],
    byte_offset: usize,
    offsets: arch::__m512i,
    byte_mask: arch::__m512i,
) -> arch::__m512i {
    // SAFETY: callers provide one full 48-byte input block. The helper masks
    // gather lane 15 and returns RGB values for exactly the first 15 pixels.
    let (red, green, blue) =
        unsafe { super::convert_impl::ycbcr_rgb_lanes(source, byte_offset, offsets, byte_mask) };
    let weighted = arch::_mm512_add_epi32(
        arch::_mm512_add_epi32(
            arch::_mm512_mullo_epi32(red, arch::_mm512_set1_epi32(19_595)),
            arch::_mm512_mullo_epi32(green, arch::_mm512_set1_epi32(38_470)),
        ),
        arch::_mm512_add_epi32(
            arch::_mm512_mullo_epi32(blue, arch::_mm512_set1_epi32(7_471)),
            arch::_mm512_set1_epi32(32_768),
        ),
    );
    arch::_mm512_srai_epi32::<16>(weighted)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn gather_constants() -> (arch::__m512i, arch::__m512i) {
    (
        arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45),
        arch::_mm512_set1_epi32(0xff),
    )
}
