//! Native AArch64 luma kernels for exact grayscale source layouts.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use core::arch::aarch64::{
    uint8x8_t, uint8x16_t, uint16x8_t, vaddq_u16, vcombine_u8, vdupq_n_u16, vget_high_u8,
    vget_low_u8, vld2q_u8, vld4q_u8, vmovl_u8, vmovn_u16, vmulq_n_u16, vshrq_n_u16, vst1q_u8,
    vsubq_u16,
};

/// Computes eight exact Pillow luma values from widened RGB channels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[inline]
#[allow(unsafe_code, reason = "NEON is enabled for this module")]
fn luma_half(red: uint16x8_t, green: uint16x8_t, blue: uint16x8_t) -> uint8x8_t {
    // SAFETY: this module is compiled only with NEON enabled.
    unsafe {
        let base = vaddq_u16(
            vaddq_u16(vmulq_n_u16(red, 77), vmulq_n_u16(green, 150)),
            vmulq_n_u16(blue, 29),
        );
        let residual = vaddq_u16(
            vaddq_u16(
                vsubq_u16(vmulq_n_u16(green, 70), vmulq_n_u16(red, 117)),
                vmulq_n_u16(blue, 47),
            ),
            vdupq_n_u16(32768),
        );
        vmovn_u16(vshrq_n_u16(vaddq_u16(base, vshrq_n_u16(residual, 8)), 8))
    }
}

/// Computes sixteen exact luma values from three byte channels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[inline]
#[allow(unsafe_code, reason = "NEON is enabled for this module")]
pub(crate) fn luma(red: uint8x16_t, green: uint8x16_t, blue: uint8x16_t) -> uint8x16_t {
    // SAFETY: this module is compiled only with NEON enabled.
    unsafe {
        vcombine_u8(
            luma_half(
                vmovl_u8(vget_low_u8(red)),
                vmovl_u8(vget_low_u8(green)),
                vmovl_u8(vget_low_u8(blue)),
            ),
            luma_half(
                vmovl_u8(vget_high_u8(red)),
                vmovl_u8(vget_high_u8(green)),
                vmovl_u8(vget_high_u8(blue)),
            ),
        )
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn output_for(source: &[u8], channels: usize) -> Result<Vec<u8>, PilError> {
    if source.len() % channels != 0 {
        return Err(PilError::InternalError(
            "Grayscale source has an incomplete pixel".into(),
        ));
    }
    try_buffer_with_capacity(source.len() / channels)
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn straight_block(source: &[u8], buffer: &mut [u8; 64]) {
    for (pixel, straight) in source.chunks_exact(4).zip(buffer.chunks_exact_mut(4)) {
        let alpha = pixel[3];
        for channel in 0..3 {
            straight[channel] = crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(
                pixel[channel],
                alpha,
            );
        }
        straight[3] = alpha;
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn append_tail<const PREMULTIPLIED: bool>(source: &[u8], output: &mut Vec<u8>) {
    output.extend(source.chunks_exact(4).map(|pixel| {
        let mut rgb = [pixel[0], pixel[1], pixel[2]];
        if PREMULTIPLIED {
            for channel in &mut rgb {
                *channel = crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(
                    *channel, pixel[3],
                );
            }
        }
        crate::color::rgb_to_luma_u8(rgb[0], rgb[1], rgb[2])
    }));
}

/// Runs NEON luma on native four-byte pixels.
// VERIFY: source=reviewed@2027-01-02/neon-direct-luma; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute<const PREMULTIPLIED: bool>(
    source: &[u8],
) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(64);
    let full_pixels = source.len() / 64 * 16;
    for (index, input) in blocks.by_ref().enumerate() {
        let mut straight = [0u8; 64];
        let input = if PREMULTIPLIED {
            straight_block(input, &mut straight);
            &straight[..]
        } else {
            input
        };
        // SAFETY: each input block has 64 initialized bytes. The output
        // reservation covers all full blocks, each of which writes 16 bytes.
        unsafe {
            let channels = vld4q_u8(input.as_ptr());
            let values = luma(channels.0, channels.1, channels.2);
            vst1q_u8(output.as_mut_ptr().add(index * 16), values);
        }
    }
    // SAFETY: the loop initialized exactly the full-pixel prefix.
    unsafe { output.set_len(full_pixels) };
    let tail = blocks.remainder();
    append_tail::<PREMULTIPLIED>(tail, &mut output);
    Ok((output, (source.len() / 64) as u64, (tail.len() / 4) as u64))
}

/// Extracts native luma from two-byte LA pixels.
// VERIFY: source=reviewed@2027-01-02/neon-direct-la; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute_la(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 2)?;
    let mut blocks = source.chunks_exact(32);
    let full_pixels = source.len() / 32 * 16;
    for (index, input) in blocks.by_ref().enumerate() {
        // SAFETY: each input block has 32 initialized bytes; the reserved
        // output covers 16 bytes per complete block.
        unsafe {
            let channels = vld2q_u8(input.as_ptr());
            vst1q_u8(output.as_mut_ptr().add(index * 16), channels.0);
        }
    }
    // SAFETY: all bytes in the full-block prefix have been initialized.
    unsafe { output.set_len(full_pixels) };
    let tail = blocks.remainder();
    output.extend(tail.chunks_exact(2).map(|pixel| pixel[0]));
    Ok((output, (source.len() / 32) as u64, (tail.len() / 2) as u64))
}
