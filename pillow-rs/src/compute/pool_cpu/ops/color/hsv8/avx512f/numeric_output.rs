//! AVX-512F HSV-to-I/F strategies in the native four-byte output carrier.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by prepared AVX-512F strategies"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::pixel;
use crate::compute::pool_cpu::ops::color::helpers::convert::rgb_luma_avx512f::rounded_luma_lanes;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage, RgbaImage};

const PIXELS_PER_BLOCK: usize = 16;

/// Executes the selected HSV-to-I/F AVX-512F strategy.
///
/// # Safety
/// The selection must be admitted for this source and target by Convert after
/// the injected execution context confirms AVX-512F on the host.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    let input = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let pixels = input.total_pixels();
    if source.as_raw().len() != input.total_bytes() || pixels < PIXELS_PER_BLOCK {
        return Err(PilError::InternalError(
            "HSV numeric AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    let factors = crate::color::hsv_factors();
    if factors.len() != 256 * 256 {
        return Err(PilError::InternalError(
            "HSV AVX-512F factor table has an invalid extent".into(),
        ));
    }
    let output_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let mut output = output_dims.try_alloc_buffer()?;
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    // SAFETY: input/output extents, factor-table extent, complete blocks, and
    // the selected AVX-512F context are validated above.
    unsafe {
        match target {
            Mode::ImageI32 => store_i32_blocks(source.as_raw(), factors, &mut output, blocks),
            Mode::ImageF32 => store_f32_blocks(source.as_raw(), factors, &mut output, blocks),
            _ => {
                return Err(PilError::InternalError(
                    "HSV selected an undeclared AVX-512F numeric target".into(),
                ));
            }
        }
    }
    for block in 0..blocks {
        let last_pixel = (block + 1) * PIXELS_PER_BLOCK - 1;
        write_scalar_pixel(source.as_raw(), target, &mut output, last_pixel);
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), target, &mut output, pixel);
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail((blocks + pixels - vector_pixels) as u64);
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("HSV numeric output shape mismatch".into()))?;
    match target {
        Mode::ImageI32 => Ok(DynamicImage::ImageI32(image)),
        Mode::ImageF32 => Ok(DynamicImage::ImageF32(image)),
        _ => Err(PilError::InternalError(
            "HSV selected an undeclared AVX-512F numeric target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if !matches!(target, Mode::ImageI32 | Mode::ImageF32)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageHsv8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::ConvertFourByteAvx512F {
                target_mode: target,
                source_bytes_per_pixel: 3,
            })
    {
        return Err(PilError::InternalError(
            "HSV numeric output received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], target: Mode, output: &mut [u8], pixel_index: usize) {
    let input_offset = pixel_index * 3;
    let [red, green, blue] = crate::color::hsv_pixel_to_rgb(
        source[input_offset],
        source[input_offset + 1],
        source[input_offset + 2],
    );
    let value = match target {
        Mode::ImageI32 => pixel::scalar_i32_rgb(red, green, blue),
        Mode::ImageF32 => pixel::scalar_f32_rgb(red, green, blue),
        _ => unreachable!("validated HSV numeric target"),
    };
    let output_offset = pixel_index * 4;
    output[output_offset..output_offset + 4].copy_from_slice(&value);
}

/// Writes complete HSV-to-I blocks using Pillow's rounded L arithmetic.
///
/// # Safety
/// AVX-512F must be available; each block has 48 readable source bytes and 64
/// writable output bytes, and the factor table contains 65,536 entries.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn store_i32_blocks(source: &[u8], factors: &[[f32; 3]], output: &mut [u8], blocks: usize) {
    for block in 0..blocks {
        let pixel = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller validates a complete input and output block; the
        // shared HSV gather masks lane fifteen for scalar correction.
        let luma = unsafe { luma_lanes(source, factors, pixel * 3) };
        // SAFETY: sixteen 32-bit output slots are available in this block.
        unsafe { arch::_mm512_storeu_si512(output.as_mut_ptr().add(pixel * 4).cast(), luma) };
    }
}

/// Writes complete HSV-to-F blocks using Pillow's weighted float32 arithmetic.
///
/// # Safety
/// AVX-512F must be available; each block has 48 readable source bytes and 64
/// writable output bytes, and the factor table contains 65,536 entries.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn store_f32_blocks(source: &[u8], factors: &[[f32; 3]], output: &mut [u8], blocks: usize) {
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let divisor = arch::_mm512_set1_ps(1000.0);
    for block in 0..blocks {
        let pixel = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller validates a complete input and output block; the
        // shared HSV gather masks lane fifteen for scalar correction.
        let (red, green, blue) =
            unsafe { super::convert_impl::hsv_rgb_lanes(source, factors, pixel * 3) };
        let weighted = {
            let red = arch::_mm512_mullo_epi32(red, red_weight);
            let green = arch::_mm512_mullo_epi32(green, green_weight);
            let blue = arch::_mm512_mullo_epi32(blue, blue_weight);
            arch::_mm512_add_epi32(arch::_mm512_add_epi32(red, green), blue)
        };
        let values = { arch::_mm512_div_ps(arch::_mm512_cvtepi32_ps(weighted), divisor) };
        // SAFETY: sixteen f32 output slots are available in this block.
        unsafe { arch::_mm512_storeu_ps(output.as_mut_ptr().add(pixel * 4).cast(), values) };
    }
}

/// Calculates Pillow's rounded HSV-to-L lanes for fifteen packed pixels.
///
/// # Safety
/// AVX-512F must be available. `byte_offset` must address a complete 48-byte
/// HSV block in `source`, and `factors` must contain 65,536 entries.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn luma_lanes(source: &[u8], factors: &[[f32; 3]], byte_offset: usize) -> arch::__m512i {
    // SAFETY: caller guarantees one complete packed block; its gather masks
    // lane fifteen so the source read remains inside the 48-byte extent.
    let (red, green, blue) =
        unsafe { super::convert_impl::hsv_rgb_lanes(source, factors, byte_offset) };
    // SAFETY: hsv_rgb_lanes returns exact channel integers in 0..=255.
    unsafe { rounded_luma_lanes(red, green, blue) }
}
