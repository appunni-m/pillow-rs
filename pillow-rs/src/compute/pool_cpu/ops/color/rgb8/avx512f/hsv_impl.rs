//! AVX-512F RGB24-to-HSV strategy.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by the prepared AVX-512F strategy"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::hsv_avx512f::{
    HsvBlock, calculate_hsv_lanes, vector_pixel,
};
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;
const ACTIVE_LANES: u16 = 0x7fff;

/// Executes the selected RGB8-to-HSV AVX-512F strategy.
///
/// # Safety
/// `selection` must be admitted by the RGB8 Convert support contract after
/// the execution context confirms AVX-512F is available on the current CPU.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    let source_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != source_dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGB8-to-HSV AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = output_dimensions.try_alloc_buffer()?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;
    // SAFETY: checked dimensions provide complete 48-byte RGB24 and output blocks.
    unsafe { convert_blocks(source.as_raw(), &mut output, vector_blocks) };
    for block in 0..vector_blocks {
        write_scalar_pixel(source.as_raw(), &mut output, block * PIXELS_PER_BLOCK + 15);
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), &mut output, pixel);
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (vector_blocks + pixels - vector_pixels) as u64,
    );
    let image = RgbImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB8-to-HSV output shape mismatch".into()))?;
    Ok(DynamicImage::ImageHsv8(image))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if target != Mode::ImageHsv8
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageRgb8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertRgb24Avx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "RGB8-to-HSV received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

/// Vectorizes channel extrema, RGB ratios, and saturation for fifteen pixels.
///
/// # Safety
/// AVX-512F must be available. Each block has 48 readable RGB bytes; the
/// masked sixteenth gather lane is handled by the scalar caller.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: checked source extents contain this complete 48-byte block.
        let block_source = unsafe { source.as_ptr().add(pixel_offset * 3) };
        // SAFETY: the caller validates AVX-512F and `block_source` spans 48 bytes.
        let channels = unsafe { calculate_block(block_source) };
        for lane in 0..PIXELS_PER_BLOCK - 1 {
            let output_offset = (pixel_offset + lane) * 3;
            output[output_offset..output_offset + 3]
                .copy_from_slice(&vector_pixel(&channels, lane));
        }
    }
}

/// Gathers a packed RGB block and delegates its channels to the shared HSV kernel.
///
/// # Safety
/// AVX-512F must be available and `source` must point to 48 readable bytes.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn calculate_block(source: *const u8) -> HsvBlock {
    // SAFETY: the caller guarantees 48 readable bytes; lanes 0–14 gather four
    // bytes at offsets 0–42 and lane 15 is masked, so no read crosses the block.
    let (red, green, blue) = unsafe {
        // `setr` preserves argument order from lane 0; ascending offsets align
        // active lanes with RGB pixels 0 through 14.
        let offsets =
            arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
        let byte_mask = arch::_mm512_set1_epi32(0xff);
        let zero = arch::_mm512_setzero_si512();
        let packed =
            arch::_mm512_mask_i32gather_epi32(zero, ACTIVE_LANES, offsets, source.cast(), 1);
        let red = arch::_mm512_and_si512(packed, byte_mask);
        let green = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
        let blue = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
        (red, green, blue)
    };
    // SAFETY: this leaf already runs under AVX-512F and the gathered channels
    // follow the same 0–14 active-lane contract as the shared converter.
    unsafe { calculate_hsv_lanes(red, green, blue) }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize) {
    let source_offset = pixel * 3;
    let output_offset = pixel * 3;
    let hsv = crate::color::rgb_pixel_to_hsv(
        source[source_offset],
        source[source_offset + 1],
        source[source_offset + 2],
    );
    output[output_offset..output_offset + 3].copy_from_slice(&hsv);
}
