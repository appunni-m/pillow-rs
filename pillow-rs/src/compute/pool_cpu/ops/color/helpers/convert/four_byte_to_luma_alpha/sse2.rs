//! SSE2 RGBA/RGBa-to-LA conversion.

use super::{append_tail, straight};
use crate::compute::pool_cpu::ops::grayscale::helpers::x86_luma::sse2;
#[cfg(target_arch = "x86")]
use std::arch::x86::{_mm_or_si128, _mm_set1_epi16, _mm_slli_epi16, _mm_storeu_si128};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{_mm_or_si128, _mm_set1_epi16, _mm_slli_epi16, _mm_storeu_si128};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(super) fn append<const PREMULTIPLIED: bool, const OPAQUE: bool>(
    source: &[u8],
    output: &mut Vec<u8>,
) -> u64 {
    let mut blocks = source.chunks_exact(32);
    for block in blocks.by_ref() {
        let mut straight_bytes = [0u8; 32];
        if PREMULTIPLIED {
            for (pixel, out) in block
                .chunks_exact(4)
                .zip(straight_bytes.chunks_exact_mut(4))
            {
                out[..3].copy_from_slice(&straight::<true>(pixel));
                out[3] = 255;
            }
        }
        let block = if PREMULTIPLIED {
            &straight_bytes[..]
        } else {
            block
        };
        // SAFETY: the selected SSE2 strategy supplies a complete 32-byte block.
        unsafe {
            let red = sse2::channel::<0>(block.as_ptr());
            let green = sse2::channel::<8>(block.as_ptr());
            let blue = sse2::channel::<16>(block.as_ptr());
            let alpha = if PREMULTIPLIED || OPAQUE {
                _mm_set1_epi16(255)
            } else {
                sse2::channel::<24>(block.as_ptr())
            };
            let luma = sse2::luma_u16(red, green, blue);
            let packed = _mm_or_si128(luma, _mm_slli_epi16::<8>(alpha));
            let mut bytes = [0u8; 16];
            _mm_storeu_si128(bytes.as_mut_ptr().cast(), packed);
            output.extend_from_slice(&bytes);
        }
    }
    append_tail::<PREMULTIPLIED, OPAQUE>(blocks.remainder(), output);
    (source.len() / 32) as u64
}
