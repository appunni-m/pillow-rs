//! AVX-512F threshold for explicit no-dither I-to-One conversion.

#![allow(unsafe_code)] // Selected only through the exact-mode AVX-512F strategy.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = dims.total_pixels();
    let samples = source.as_raw();
    if samples.len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "I-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(&selection, Mode::ImageI32, 4)?;
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let mut output =
        CheckedDims::new_allow_empty(source.width(), source.height(), 1)?.try_alloc_buffer()?;
    // SAFETY: admission validates exact I storage; each iteration reads sixteen i32 samples.
    unsafe { threshold_blocks(samples, &mut output, vector_pixels) };
    for (destination, sample) in output[vector_pixels..]
        .iter_mut()
        .zip(source.pixels().skip(vector_pixels))
    {
        let value = i32::from_le_bytes(sample.0);
        *destination = if value >= 128 { u8::MAX } else { 0 };
    }
    binary::record_execution(
        vector_pixels / binary::PIXELS_PER_BLOCK,
        pixels - vector_pixels,
    );
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("I-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let cutoff = arch::_mm512_set1_epi32(127);
    for offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each loop iteration reads sixteen little-endian I samples and writes sixteen bytes.
        unsafe {
            let samples = arch::_mm512_loadu_si512(source.as_ptr().add(offset * 4).cast());
            let mask = arch::_mm512_cmpgt_epi32_mask(samples, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}
