//! AVX-512F RGB24-to-I;16 strategies.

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

/// Executes the selected RGB8-to-I;16 AVX-512F strategy.
///
/// # Safety
/// The caller must pass a selection admitted by RGB8 Convert after the
/// execution context confirms AVX-512F is available on the current CPU.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    let source_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != source_dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGB8-to-I;16 AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = Vec::new();
    output
        .try_reserve_exact(pixels)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.resize(pixels, 0u16);

    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;
    // SAFETY: admission validates AVX-512F, source dimensions guarantee three
    // readable bytes per pixel, and each vector block reads only its first
    // fifteen four-byte gather windows and writes sixteen u16 outputs.
    unsafe {
        convert_blocks(source.as_raw().as_ptr(), output.as_mut_ptr(), vector_blocks);
    }
    for block in 0..vector_blocks {
        let pixel_index = block * PIXELS_PER_BLOCK + PIXELS_PER_BLOCK - 1;
        let offset = pixel_index * 3;
        output[pixel_index] = u16::from(crate::color::grayscale_rgb_pixel(
            &source.as_raw()[offset..offset + 3],
            32768,
        ));
    }
    for pixel_index in vector_pixels..pixels {
        let offset = pixel_index * 3;
        output[pixel_index] = u16::from(crate::color::grayscale_rgb_pixel(
            &source.as_raw()[offset..offset + 3],
            32768,
        ));
    }

    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (vector_blocks + pixels - vector_pixels) as u64,
    );
    crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_u16_buffer(
        source.width(),
        source.height(),
        target,
        output,
    )
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if !matches!(
        target,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
    ) || selection.requested_backend != Backend::Cpu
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
            "RGB8-to-I;16 received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

/// Calculates Pillow's rounded L24 value for fifteen RGB triplets per block.
///
/// # Safety
/// AVX-512F must be available. Each block covers 48 readable RGB bytes and
/// sixteen writable u16 outputs; gather lane 15 is masked off.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: *const u8, output: *mut u16, blocks: usize) {
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: the active gather lanes read four bytes at offsets 0..=42,
        // within the block's 48-byte span; sixteen u16 outputs are reserved.
        unsafe {
            let luma = super::rgb24::rounded_luma(source.add(pixel_offset * 3));
            let samples = arch::_mm512_cvtepi32_epi16(luma);
            arch::_mm256_storeu_si256(output.add(pixel_offset).cast(), samples);
        }
    }
}
