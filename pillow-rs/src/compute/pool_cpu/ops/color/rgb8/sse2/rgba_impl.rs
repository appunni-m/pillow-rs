//! SSE2 expansion of four native RGB pixels to opaque RGBA.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{RgbImage, RgbaImage};

#[cfg(target_arch = "x86")]
use std::arch::x86::{
    __m128i, _mm_and_si128, _mm_or_si128, _mm_set1_epi32, _mm_setr_epi32, _mm_slli_si128,
    _mm_srli_si128, _mm_storeu_si128,
};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    __m128i, _mm_and_si128, _mm_or_si128, _mm_set1_epi32, _mm_setr_epi32, _mm_slli_si128,
    _mm_srli_si128, _mm_storeu_si128,
};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let (pixels, bytes) = super::super::helpers::rgba::dimensions(source)?;
    let mut output = try_buffer_with_capacity(bytes)?;
    let mut blocks = source.as_raw().chunks_exact(12);
    for input in blocks.by_ref() {
        // SAFETY: SSE2 is guaranteed by this strategy and input has 12 bytes.
        let expanded = unsafe { expand(input.as_ptr()) };
        let mut packed = [0u8; 16];
        // SAFETY: the local array holds the complete 16-byte vector.
        unsafe { _mm_storeu_si128(packed.as_mut_ptr().cast(), expanded) };
        output.extend_from_slice(&packed);
    }
    for pixel in blocks.remainder().chunks_exact(3) {
        output.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    if pixels >= 4 {
        crate::compute::record_pipeline_operation_vector_blocks((pixels / 4) as u64);
        crate::compute::record_pipeline_operation_scalar_tail((pixels % 4) as u64);
        crate::compute::record_pipeline_operation_path("sse2-rgb-to-rgba");
    } else {
        crate::compute::record_pipeline_operation_path("scalar-control");
    }
    RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGBA Convert output shape mismatch".into()))
}

/// Expands twelve readable RGB bytes into sixteen RGBA bytes.
///
/// # Safety
/// The caller must establish SSE2 and provide twelve readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn expand(source: *const u8) -> __m128i {
    // SAFETY: the caller provides three complete unaligned four-byte words.
    let (first, second, third) = unsafe {
        (
            std::ptr::read_unaligned(source.cast::<i32>()),
            std::ptr::read_unaligned(source.add(4).cast::<i32>()),
            std::ptr::read_unaligned(source.add(8).cast::<i32>()),
        )
    };
    let input = _mm_setr_epi32(first, second, third, 0);
    let low24 = _mm_setr_epi32(0x00ff_ffff, 0, 0, 0);
    let pixel0 = _mm_and_si128(input, low24);
    // Move each packed triplet into its own low dword before expanding it.
    let pixel1 = _mm_and_si128(_mm_srli_si128::<3>(input), low24);
    let pixel2 = _mm_and_si128(_mm_srli_si128::<6>(input), low24);
    let pixel3 = _mm_and_si128(_mm_srli_si128::<9>(input), low24);
    let rgb = _mm_or_si128(
        _mm_or_si128(pixel0, _mm_slli_si128::<4>(pixel1)),
        _mm_or_si128(_mm_slli_si128::<8>(pixel2), _mm_slli_si128::<12>(pixel3)),
    );
    _mm_or_si128(rgb, _mm_set1_epi32(0xff00_0000u32 as i32))
}
