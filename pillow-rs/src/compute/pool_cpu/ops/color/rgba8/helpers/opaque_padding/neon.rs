//! NEON opaque fourth-lane replacement.

use std::arch::aarch64::{vld1q_u8, vorrq_u8, vst1q_u8};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(
    unsafe_code,
    reason = "NEON is enabled for this module; loads and stores cover full 16-byte blocks"
)]
pub(super) fn append(source: &[u8], output: &mut Vec<u8>) -> u64 {
    let mut chunks = source.chunks_exact(16);
    let mask = [0_u8, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    // SAFETY: the mask, each chunk, and the local output array contain 16 bytes.
    unsafe {
        let alpha = vld1q_u8(mask.as_ptr());
        for chunk in &mut chunks {
            let input = vld1q_u8(chunk.as_ptr());
            let mut lanes = [0_u8; 16];
            vst1q_u8(lanes.as_mut_ptr(), vorrq_u8(input, alpha));
            output.extend_from_slice(&lanes);
        }
    }
    let blocks = source.len() / 16;
    super::append_tail(chunks.remainder(), output);
    blocks as u64
}
