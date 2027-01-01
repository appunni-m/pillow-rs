//! SSE2 opaque fourth-lane replacement.

#[cfg(target_arch = "x86")]
use std::arch::x86::{_mm_loadu_si128, _mm_or_si128, _mm_set1_epi32, _mm_storeu_si128};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{_mm_loadu_si128, _mm_or_si128, _mm_set1_epi32, _mm_storeu_si128};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(
    unsafe_code,
    reason = "SSE2 is enabled for this module; loads and stores cover full 16-byte blocks"
)]
pub(super) fn append(source: &[u8], output: &mut Vec<u8>) -> u64 {
    let mut chunks = source.chunks_exact(16);
    // SAFETY: each chunk and the local output array contain 16 bytes. SSE2 is enabled.
    unsafe {
        let alpha = _mm_set1_epi32(0xff00_0000_u32 as i32);
        for chunk in &mut chunks {
            let input = _mm_loadu_si128(chunk.as_ptr().cast());
            let mut lanes = [0_u8; 16];
            _mm_storeu_si128(lanes.as_mut_ptr().cast(), _mm_or_si128(input, alpha));
            output.extend_from_slice(&lanes);
        }
    }
    let blocks = source.len() / 16;
    super::append_tail(chunks.remainder(), output);
    blocks as u64
}
