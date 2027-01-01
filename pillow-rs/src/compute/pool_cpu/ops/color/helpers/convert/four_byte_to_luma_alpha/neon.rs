//! NEON RGBA/RGBa-to-LA conversion.

use super::{append_tail, straight};
use crate::compute::pool_cpu::ops::grayscale::helpers::neon_luma;
use core::arch::aarch64::{uint8x16x2_t, vdupq_n_u8, vld4q_u8, vst2q_u8};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(super) fn append<const PREMULTIPLIED: bool, const OPAQUE: bool>(
    source: &[u8],
    output: &mut Vec<u8>,
) -> u64 {
    let mut blocks = source.chunks_exact(64);
    for block in blocks.by_ref() {
        let mut straight_bytes = [0u8; 64];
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
        // SAFETY: the selected NEON strategy supplies a complete 64-byte block.
        unsafe {
            let channels = vld4q_u8(block.as_ptr());
            let alpha = if PREMULTIPLIED || OPAQUE {
                vdupq_n_u8(255)
            } else {
                channels.3
            };
            let values = uint8x16x2_t(neon_luma::luma(channels.0, channels.1, channels.2), alpha);
            let mut bytes = [0u8; 32];
            vst2q_u8(bytes.as_mut_ptr(), values);
            output.extend_from_slice(&bytes);
        }
    }
    append_tail::<PREMULTIPLIED, OPAQUE>(blocks.remainder(), output);
    (source.len() / 64) as u64
}
