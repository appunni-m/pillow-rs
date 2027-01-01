//! SIMD128 RGBA/RGBa-to-LA conversion.

use super::{append_tail, straight};
use crate::compute::pool_cpu::ops::grayscale::helpers::wasm_luma;
use core::arch::wasm32::{i32x4_splat, v128_store};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(super) fn append<const PREMULTIPLIED: bool, const OPAQUE: bool>(
    source: &[u8],
    output: &mut Vec<u8>,
) -> u64 {
    let mut blocks = source.chunks_exact(16);
    for block in blocks.by_ref() {
        let mut straight_bytes = [0u8; 16];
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
        let luma = wasm_luma::luma(
            wasm_luma::channel::<4, 0>(block),
            wasm_luma::channel::<4, 1>(block),
            wasm_luma::channel::<4, 2>(block),
        );
        let alpha = if PREMULTIPLIED || OPAQUE {
            i32x4_splat(255)
        } else {
            wasm_luma::channel::<4, 3>(block)
        };
        let mut lum = [0u8; 16];
        let mut a = [0u8; 16];
        // SAFETY: both local arrays contain sixteen writable bytes.
        unsafe {
            v128_store(lum.as_mut_ptr().cast(), luma);
            v128_store(a.as_mut_ptr().cast(), alpha);
        }
        for lane in 0..4 {
            output.extend_from_slice(&[lum[lane * 4], a[lane * 4]]);
        }
    }
    append_tail::<PREMULTIPLIED, OPAQUE>(blocks.remainder(), output);
    (source.len() / 16) as u64
}
