//! SSE2 native RGBA/RGBX to packed RGB.

use super::{dimensions, finish};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{RgbImage, RgbaImage};
#[cfg(target_arch = "x86")]
use std::arch::x86::{
    __m128i, _mm_and_si128, _mm_loadu_si128, _mm_or_si128, _mm_setr_epi32, _mm_slli_si128,
    _mm_srli_si128, _mm_storeu_si128,
};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    __m128i, _mm_and_si128, _mm_loadu_si128, _mm_or_si128, _mm_setr_epi32, _mm_slli_si128,
    _mm_srli_si128, _mm_storeu_si128,
};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(
    source: &RgbaImage,
    mode: &'static str,
) -> Result<(RgbImage, u64, usize), PilError> {
    let pixels = dimensions(source, mode)?;
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let mut output = try_buffer_with_capacity(dims.total_bytes())?;
    let mut blocks = source.as_raw().chunks_exact(16);
    for input in blocks.by_ref() {
        // SAFETY: this strategy requires SSE2 and input has sixteen bytes.
        let packed = unsafe { pack(input.as_ptr()) };
        let mut bytes = [0u8; 16];
        // SAFETY: the local array holds the complete vector.
        unsafe { _mm_storeu_si128(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes[..12]);
    }
    for pixel in blocks.remainder().chunks_exact(4) {
        output.extend_from_slice(&pixel[..3]);
    }
    finish(source, output, mode, (pixels / 4) as u64)
}

/// Packs four complete four-byte pixels into the low twelve bytes.
///
/// # Safety
/// The caller must establish SSE2 and provide sixteen readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn pack(source: *const u8) -> __m128i {
    // SAFETY: the caller supplies a complete unaligned sixteen-byte block.
    let input = unsafe { _mm_loadu_si128(source.cast()) };
    let mask = _mm_setr_epi32(0x00ff_ffff, 0, 0, 0);
    let p0 = _mm_and_si128(input, mask);
    let p1 = _mm_and_si128(_mm_srli_si128::<4>(input), mask);
    let p2 = _mm_and_si128(_mm_srli_si128::<8>(input), mask);
    let p3 = _mm_and_si128(_mm_srli_si128::<12>(input), mask);
    _mm_or_si128(
        _mm_or_si128(p0, _mm_slli_si128::<3>(p1)),
        _mm_or_si128(_mm_slli_si128::<6>(p2), _mm_slli_si128::<9>(p3)),
    )
}
