//! AVX-512F RGB24-to-L strategy.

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
use crate::raster::{DynamicImage, GrayImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;

/// Executes the selected RGB8-to-L AVX-512F strategy.
///
/// # Safety
/// `selection` must be admitted by the RGB8 Convert support contract after
/// the execution context confirms AVX-512F is available on the current CPU.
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
            "RGB8-to-L AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = output_dimensions.try_alloc_buffer()?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;
    // SAFETY: checked extents provide 48 source bytes and 16 output bytes per block.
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
    let image = GrayImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB8-to-L output shape mismatch".into()))?;
    Ok(DynamicImage::ImageLuma8(image))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if target != Mode::ImageLuma8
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
            "RGB8-to-L received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize) {
    let offset = pixel * 3;
    output[pixel] = crate::color::grayscale_rgb_pixel(&source[offset..offset + 3], 32_768);
}

/// Writes the first fifteen L samples in every complete RGB24 block.
///
/// # Safety
/// AVX-512F must be available; each block contains 48 readable input bytes
/// and 16 writable output bytes.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: this block begins within the checked complete input span.
        let luma = unsafe { super::rgb24::rounded_luma(source.as_ptr().add(pixel_offset * 3)) };
        // SAFETY: the output block has sixteen writable bytes; lane 15 is
        // overwritten by the scalar route because its four-byte gather is masked.
        unsafe {
            let bytes = arch::_mm512_cvtepi32_epi8(luma);
            arch::_mm_storeu_si128(output.as_mut_ptr().add(pixel_offset).cast(), bytes);
        }
    }
}
