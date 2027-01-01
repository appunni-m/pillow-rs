//! NEON premultiplication of native RGBA bytes.

use super::super::helpers::premultiply;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};
use core::arch::aarch64::{
    uint8x16_t, uint8x16x4_t, vaddq_u16, vcombine_u8, vdupq_n_u16, vget_high_u8, vget_low_u8,
    vld4q_u8, vmovn_u16, vmull_u8, vshrq_n_u16, vst4q_u8,
};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let mut output = premultiply::prepare(source)?;
    let mut blocks = source.as_raw().chunks_exact(64);
    for input in blocks.by_ref() {
        // SAFETY: input and local output each contain sixty-four bytes.
        let bytes = unsafe { block(input.as_ptr()) };
        output.extend_from_slice(&bytes);
    }
    premultiply::append_tail(blocks.remainder(), &mut output);
    premultiply::finish(source, output, (source.as_raw().len() / 64) as u64)
}

/// # Safety
/// Requires NEON and sixty-four readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
unsafe fn block(source: *const u8) -> [u8; 64] {
    // SAFETY: the caller provides one complete structure of sixteen pixels.
    unsafe {
        let input = vld4q_u8(source);
        let scale = |value: uint8x16_t| {
            let part = |channel, alpha| {
                let product = vmull_u8(channel, alpha);
                let biased = vaddq_u16(product, vdupq_n_u16(128));
                vmovn_u16(vshrq_n_u16(vaddq_u16(biased, vshrq_n_u16(biased, 8)), 8))
            };
            vcombine_u8(
                part(vget_low_u8(value), vget_low_u8(input.3)),
                part(vget_high_u8(value), vget_high_u8(input.3)),
            )
        };
        let result = uint8x16x4_t(scale(input.0), scale(input.1), scale(input.2), input.3);
        let mut bytes = [0u8; 64];
        vst4q_u8(bytes.as_mut_ptr(), result);
        bytes
    }
}
