//! WebAssembly SIMD128 opaque fourth-lane replacement.

use std::arch::wasm32::{i32x4_splat, v128_load, v128_or, v128_store};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(
    unsafe_code,
    reason = "SIMD128 is enabled for this module; loads and stores cover full 16-byte blocks"
)]
pub(super) fn append(source: &[u8], output: &mut Vec<u8>) -> u64 {
    let mut chunks = source.chunks_exact(16);
    // SAFETY: each chunk and the local output array contain 16 bytes.
    unsafe {
        let alpha = i32x4_splat(0xff00_0000_u32 as i32);
        for chunk in &mut chunks {
            let input = v128_load(chunk.as_ptr().cast());
            let mut lanes = [0_u8; 16];
            v128_store(lanes.as_mut_ptr().cast(), v128_or(input, alpha));
            output.extend_from_slice(&lanes);
        }
    }
    let blocks = source.len() / 16;
    super::append_tail(chunks.remainder(), output);
    blocks as u64
}
