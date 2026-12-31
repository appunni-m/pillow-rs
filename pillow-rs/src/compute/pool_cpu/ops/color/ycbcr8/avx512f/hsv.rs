//! AVX-512F YCbCr-to-HSV conversion using the RGB HSV lane kernel.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by the prepared AVX-512F strategy"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(&selection)?;
    let input = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != input.total_bytes() || input.total_pixels() < PIXELS_PER_BLOCK {
        return Err(PilError::InternalError(
            "YCbCr-to-HSV AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    let output_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let pixels = input.total_pixels();
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    let mut output = output_dims.try_alloc_buffer()?;
    // SAFETY: every block covers checked 48-byte source and destination spans;
    // AVX-512F is selected by the admitted strategy.
    unsafe { convert_blocks(source.as_raw(), &mut output, blocks) };
    for block in 0..blocks {
        write_scalar_pixel(source.as_raw(), &mut output, block * PIXELS_PER_BLOCK + 15);
    }
    for pixel_index in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), &mut output, pixel_index);
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail((blocks + pixels - vector_pixels) as u64);
    let image = RgbImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("YCbCr-to-HSV output shape mismatch".into()))?;
    Ok(DynamicImage::ImageHsv8(image))
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(selection: &StrategySelection) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageYCbCr8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::ConvertRgb24Avx512F {
                target_mode: Mode::ImageHsv8,
            })
    {
        return Err(PilError::InternalError(
            "YCbCr-to-HSV received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

/// Converts gathered YCbCr values through the shared RGB-to-HSV lane kernel.
///
/// # Safety
/// AVX-512F must be available. Each block contains 48 readable input bytes
/// and 48 output bytes; gather lane 15 is reserved for scalar conversion.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    let offsets =
        arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller validates a complete 48-byte source block; lane
        // 15 is masked by the YCbCr gather helper.
        let (red, green, blue) = unsafe {
            super::convert_impl::ycbcr_rgb_lanes(source, pixel_offset * 3, offsets, byte_mask)
        };
        // SAFETY: the RGB lanes contain values for active pixels 0 through 14.
        let hsv = unsafe {
            crate::compute::pool_cpu::ops::color::helpers::convert::hsv_avx512f::calculate_hsv_lanes(
                red, green, blue,
            )
        };
        for lane in 0..PIXELS_PER_BLOCK - 1 {
            let destination = (pixel_offset + lane) * 3;
            let pixel =
                crate::compute::pool_cpu::ops::color::helpers::convert::hsv_avx512f::vector_pixel(
                    &hsv, lane,
                );
            output[destination..destination + 3].copy_from_slice(&pixel);
        }
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel_index: usize) {
    let source_offset = pixel_index * 3;
    let [red, green, blue] = crate::color::ycbcr_pixel_to_rgb(
        source[source_offset],
        source[source_offset + 1],
        source[source_offset + 2],
    );
    let hsv = crate::color::rgb_pixel_to_hsv(red, green, blue);
    let destination = pixel_index * 3;
    output[destination..destination + 3].copy_from_slice(&hsv);
}
