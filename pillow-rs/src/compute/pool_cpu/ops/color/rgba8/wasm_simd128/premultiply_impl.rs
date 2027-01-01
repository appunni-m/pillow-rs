//! SIMD128 premultiplication of native RGBA bytes.

use super::super::helpers::premultiply;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};
use core::arch::wasm32::{
    i8x16_shuffle, u8x16_narrow_i16x8, u16x8_add, u16x8_extmul_high_u8x16, u16x8_extmul_low_u8x16,
    u16x8_shr, u16x8_splat, v128_load, v128_store,
};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let mut output = premultiply::prepare(source)?;
    let mut blocks = source.as_raw().chunks_exact(16);
    for input in blocks.by_ref() {
        // SAFETY: input and the local output each contain sixteen bytes.
        let bytes = unsafe { block(input.as_ptr()) };
        output.extend_from_slice(&bytes);
    }
    premultiply::append_tail(blocks.remainder(), &mut output);
    premultiply::finish(source, output, (source.as_raw().len() / 16) as u64)
}

/// # Safety
/// Requires SIMD128 and sixteen readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
unsafe fn block(source: *const u8) -> [u8; 16] {
    // SAFETY: the caller provides one complete unaligned vector.
    unsafe {
        let input = v128_load(source.cast());
        let alpha =
            i8x16_shuffle::<3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15>(input, input);
        let scale = |value| {
            let biased = u16x8_add(value, u16x8_splat(128));
            u16x8_shr(u16x8_add(biased, u16x8_shr(biased, 8)), 8)
        };
        let low = scale(u16x8_extmul_low_u8x16(input, alpha));
        let high = scale(u16x8_extmul_high_u8x16(input, alpha));
        let scaled = u8x16_narrow_i16x8(low, high);
        let result =
            i8x16_shuffle::<0, 1, 2, 19, 4, 5, 6, 23, 8, 9, 10, 27, 12, 13, 14, 31>(scaled, input);
        let mut bytes = [0u8; 16];
        v128_store(bytes.as_mut_ptr().cast(), result);
        bytes
    }
}
