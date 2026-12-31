//! AVX-512F HSV-to-RGB24 conversion with exact three-byte packing.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by the prepared AVX-512F strategy"
)]

use crate::checked_dims::CheckedDims;
use crate::compute::{
    Architecture,
    pool_cpu::ops::color::helpers::convert::rgb24_pack_avx512f::store_rgb24_block,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;

/// Converts the selected HSV source to packed RGB pixels using AVX-512F.
///
/// # Safety
/// The selection must be admitted for HSV-to-RGB after the injected context
/// confirms AVX-512F support on the current host.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(&selection)?;
    let input = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let pixels = input.total_pixels();
    if source.as_raw().len() != input.total_bytes() || pixels < PIXELS_PER_BLOCK {
        return Err(PilError::InternalError(
            "HSV-to-RGB AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    let factors = crate::color::hsv_factors();
    if factors.len() != 256 * 256 {
        return Err(PilError::InternalError(
            "HSV AVX-512F factor table has an invalid extent".into(),
        ));
    }
    let output_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let mut output = output_dims.try_alloc_buffer()?;
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    // SAFETY: dimensions, buffer extents, factor table, selected context, and
    // complete sixteen-pixel source/output blocks are checked above.
    unsafe { convert_blocks(source.as_raw(), factors, &mut output, blocks) };
    for block in 0..blocks {
        write_scalar_pixel(
            source.as_raw(),
            &mut output,
            (block + 1) * PIXELS_PER_BLOCK - 1,
        );
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), &mut output, pixel);
    }
    record_execution(blocks, vector_pixels, pixels);
    let image = RgbImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("HSV-to-RGB output shape mismatch".into()))?;
    Ok(DynamicImage::ImageRgb8(image))
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(selection: &StrategySelection) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageHsv8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::ConvertRgb24Avx512F {
                target_mode: Mode::ImageRgb8,
            })
    {
        return Err(PilError::InternalError(
            "HSV-to-RGB received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize) {
    let source_offset = pixel * 3;
    let destination = pixel * 3;
    let rgb = crate::color::hsv_pixel_to_rgb(
        source[source_offset],
        source[source_offset + 1],
        source[source_offset + 2],
    );
    output[destination..destination + 3].copy_from_slice(&rgb);
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn record_execution(blocks: usize, vector_pixels: usize, pixels: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail((blocks + pixels - vector_pixels) as u64);
}

/// Converts fifteen HSV pixels per complete block and packs the channel lanes.
///
/// # Safety
/// AVX-512F must be available. Every block must have 48 readable input bytes
/// and 48 writable output bytes; lane 15 is repaired by the scalar caller.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], factors: &[[f32; 3]], output: &mut [u8], blocks: usize) {
    for block in 0..blocks {
        let pixel = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller checks full blocks and the HSV gather masks lane 15.
        let (red, green, blue) =
            unsafe { super::convert_impl::hsv_rgb_lanes(source, factors, pixel * 3) };
        // SAFETY: output dimensions reserve 48 bytes per block; channel lanes
        // are rounded HSV results in 0..=255, with lane 15 set to zero.
        unsafe { store_rgb24_block(red, green, blue, output.as_mut_ptr().add(pixel * 3)) };
    }
}
