//! AVX-512F LA-to-One conversion.

#![allow(unsafe_code)] // The operation context selects this exact AVX-512F strategy.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, GrayImage, Mode};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &GrayAlphaImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let pixels = dims.total_pixels();
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "LA-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(&selection, Mode::ImageLumaA8, 2)?;
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let mut output =
        CheckedDims::new_allow_empty(source.width(), source.height(), 1)?.try_alloc_buffer()?;
    // SAFETY: the exact LA layout and complete 16-pixel blocks were validated.
    unsafe { threshold_blocks(source.as_raw(), &mut output, vector_pixels) };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.as_raw()[vector_pixels * 2..].chunks_exact(2))
    {
        *destination = if pixel[0] >= 128 { u8::MAX } else { 0 };
    }
    binary::record_execution(
        vector_pixels / binary::PIXELS_PER_BLOCK,
        pixels - vector_pixels,
    );
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("LA-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let low_byte = arch::_mm512_set1_epi32(0xff);
    let cutoff = arch::_mm512_set1_epi32(127);
    for offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each block reads sixteen packed LA words and writes sixteen output bytes.
        unsafe {
            let packed = arch::_mm256_loadu_si256(source.as_ptr().add(offset * 2).cast());
            let widened = arch::_mm512_cvtepu16_epi32(packed);
            let luma = arch::_mm512_and_si512(widened, low_byte);
            let mask = arch::_mm512_cmpgt_epi32_mask(luma, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}
