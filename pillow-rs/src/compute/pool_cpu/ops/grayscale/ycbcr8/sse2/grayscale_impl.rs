//! SSE2 extraction of native YCbCr luma on x86.

use super::super::default::grayscale_impl as scalar;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
#[cfg(target_arch = "x86")]
use std::arch::x86::{
    __m128i, _mm_cvtsi128_si32, _mm_packs_epi32, _mm_packus_epi16, _mm_setr_epi32,
    _mm_setzero_si128,
};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    __m128i, _mm_cvtsi128_si32, _mm_packs_epi32, _mm_packus_epi16, _mm_setr_epi32,
    _mm_setzero_si128,
};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    let source = scalar::logical_source(input)?;
    let mut output = try_buffer_with_capacity(source.len() / 3)?;
    let mut blocks = source.chunks_exact(12);
    for input in blocks.by_ref() {
        // SAFETY: the selected SSE2 target provides four complete triples.
        // Each gathered dword is in 0..=255, so both packs are exact.
        let bytes = unsafe {
            let packed = extract(input.as_ptr());
            let words = _mm_packs_epi32(packed, _mm_setzero_si128());
            let packed = _mm_packus_epi16(words, _mm_setzero_si128());
            _mm_cvtsi128_si32(packed).to_le_bytes()
        };
        output.extend_from_slice(&bytes);
    }
    let tail = blocks.remainder();
    output.extend(tail.chunks_exact(3).map(|pixel| pixel[0]));
    Ok((output, (source.len() / 12) as u64, (tail.len() / 3) as u64))
}

/// Gathers four Y samples from a complete twelve-byte block.
///
/// # Safety
/// The caller must establish SSE2 and provide twelve readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn extract(source: *const u8) -> __m128i {
    // SAFETY: the caller supplies a complete block and SSE2.
    unsafe {
        _mm_setr_epi32(
            i32::from(*source),
            i32::from(*source.add(3)),
            i32::from(*source.add(6)),
            i32::from(*source.add(9)),
        )
    }
}
