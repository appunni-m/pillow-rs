//! AVX-512F float32-to-luma conversion for Pillow's F mode.

#![allow(unsafe_code)]

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{GrayImage, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const PIXELS_PER_BLOCK: usize = 16;

/// Converts F samples with AVX-512F, preserving the Default clamp and truncation.
///
/// # Safety
///
/// The caller must ensure the current CPU supports AVX-512F.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(input: &RgbaImage) -> Result<GrayImage, PilError> {
    // SAFETY: this function's caller proves AVX-512F support.
    unsafe { execute_with_path(input, "avx512f-f32-to-luma") }
}

/// Converts F samples while recording the exact owning operation route.
///
/// # Safety
/// The caller must ensure the current CPU supports AVX-512F.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) unsafe fn execute_with_path(
    input: &RgbaImage,
    path: &'static str,
) -> Result<GrayImage, PilError> {
    let dims = CheckedDims::new_allow_empty(input.width(), input.height(), 4)?;
    let pixels = dims.total_pixels();
    let source = input.as_raw();
    if source.len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "F-to-L AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let mut output = GrayImage::try_new(input.width(), input.height())?;
    let output_bytes = output.as_raw_mut();
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    // SAFETY: the Convert and Grayscale guards require exact four-byte F
    // storage and at least one complete sixteen-pixel AVX-512F block.
    unsafe { convert_blocks(source, output_bytes, vector_pixels) };
    for (target, bytes) in output_bytes[vector_pixels..]
        .iter_mut()
        .zip(source[vector_pixels * 4..].chunks_exact(4))
    {
        let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        // NO_PILLOW_SUPPORT: Pillow's F-to-L result is undefined for NaN;
        // the Rust Default path deterministically casts NaN to zero.
        *target = value.clamp(0.0, 255.0) as u8;
    }
    record_path(pixels, vector_pixels, path);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn record_path(pixels: usize, vector_pixels: usize, path: &'static str) {
    if pixels == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return;
    }
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    crate::compute::record_pipeline_operation_path(path);
}

/// Converts complete sixteen-sample blocks into clamped, truncated bytes.
///
/// # Safety
///
/// The caller must ensure the current CPU supports AVX-512F and that `pixels`
/// is a multiple of sixteen within both slices' extents.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let zero = arch::_mm512_setzero_ps();
    let maximum = arch::_mm512_set1_ps(255.0);
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: `pixels` is a multiple of sixteen and the source has four
        // bytes per pixel; output has one writable byte per source pixel.
        unsafe {
            let values = arch::_mm512_loadu_ps(source.as_ptr().add(offset * 4).cast());
            let nan = arch::_mm512_cmp_ps_mask(values, values, arch::_CMP_UNORD_Q);
            let finite = arch::_mm512_mask_mov_ps(values, nan, zero);
            let clamped = arch::_mm512_min_ps(arch::_mm512_max_ps(finite, zero), maximum);
            let integers = arch::_mm512_cvttps_epi32(clamped);
            let bytes = arch::_mm512_cvtepi32_epi8(integers);
            arch::_mm_storeu_si128(output.as_mut_ptr().add(offset).cast(), bytes);
        }
    }
}
