//! WebAssembly SIMD128 grayscale kernels for native pixel layouts.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use core::arch::wasm32::{
    i32x4, i32x4_add, i32x4_extract_lane, i32x4_mul, i32x4_splat, i32x4_sub, u32x4_shr, v128,
};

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
pub(crate) fn luma(red: v128, green: v128, blue: v128) -> v128 {
    let sum = i32x4_add(
        i32x4_add(
            i32x4_mul(red, i32x4_splat(19595)),
            i32x4_mul(green, i32x4_splat(38470)),
        ),
        i32x4_add(i32x4_mul(blue, i32x4_splat(7471)), i32x4_splat(32768)),
    );
    u32x4_shr(sum, 16)
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn append_tail<const CHANNELS: usize, const PREMULTIPLIED: bool, const CMYK: bool>(
    source: &[u8],
    output: &mut Vec<u8>,
) {
    output.extend(source.chunks_exact(CHANNELS).map(|pixel| {
        let mut rgb = [pixel[0], pixel[1], pixel[2]];
        if CMYK {
            let ink = 255 - pixel[3];
            for channel in &mut rgb {
                *channel = ink - crate::color::grayscale_cmyk_muldiv255_byte(*channel, ink);
            }
        } else if PREMULTIPLIED {
            for channel in &mut rgb {
                *channel = crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(
                    *channel, pixel[3],
                );
            }
        }
        crate::color::rgb_to_luma_u8(rgb[0], rgb[1], rgb[2])
    }));
}

/// Gathers four native pixels into dword lanes before vector arithmetic.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn channel<const CHANNELS: usize, const CHANNEL: usize>(source: &[u8]) -> v128 {
    i32x4(
        i32::from(source[CHANNEL]),
        i32::from(source[CHANNELS + CHANNEL]),
        i32::from(source[2 * CHANNELS + CHANNEL]),
        i32::from(source[3 * CHANNELS + CHANNEL]),
    )
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn cmyk_channel(channel: v128, ink: v128) -> v128 {
    let value = i32x4_add(i32x4_mul(channel, ink), i32x4_splat(128));
    let rounded = u32x4_shr(i32x4_add(u32x4_shr(value, 8), value), 8);
    i32x4_sub(ink, rounded)
}

/// Runs SIMD128 on RGB or four-byte native source pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute<const CHANNELS: usize, const PREMULTIPLIED: bool, const CMYK: bool>(
    source: &[u8],
) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, CHANNELS)?;
    let mut blocks = source.chunks_exact(CHANNELS * 4);
    for input in blocks.by_ref() {
        let mut straight = [0u8; 16];
        let input = if PREMULTIPLIED {
            for (pixel, out) in input.chunks_exact(4).zip(straight.chunks_exact_mut(4)) {
                for index in 0..3 {
                    out[index] = crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(
                        pixel[index],
                        pixel[3],
                    );
                }
                out[3] = pixel[3];
            }
            &straight[..]
        } else {
            input
        };
        let red = channel::<CHANNELS, 0>(input);
        let green = channel::<CHANNELS, 1>(input);
        let blue = channel::<CHANNELS, 2>(input);
        let values = if CMYK {
            let ink = i32x4_sub(i32x4_splat(255), channel::<CHANNELS, 3>(input));
            luma(
                cmyk_channel(red, ink),
                cmyk_channel(green, ink),
                cmyk_channel(blue, ink),
            )
        } else {
            luma(red, green, blue)
        };
        output.extend([
            i32x4_extract_lane::<0>(values) as u8,
            i32x4_extract_lane::<1>(values) as u8,
            i32x4_extract_lane::<2>(values) as u8,
            i32x4_extract_lane::<3>(values) as u8,
        ]);
    }
    let tail = blocks.remainder();
    append_tail::<CHANNELS, PREMULTIPLIED, CMYK>(tail, &mut output);
    Ok((
        output,
        (source.len() / (CHANNELS * 4)) as u64,
        (tail.len() / CHANNELS) as u64,
    ))
}

/// Extracts the luma samples from native LA pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute_la(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 2)?;
    let mut blocks = source.chunks_exact(8);
    for input in blocks.by_ref() {
        let values = channel::<2, 0>(input);
        output.extend([
            i32x4_extract_lane::<0>(values) as u8,
            i32x4_extract_lane::<1>(values) as u8,
            i32x4_extract_lane::<2>(values) as u8,
            i32x4_extract_lane::<3>(values) as u8,
        ]);
    }
    let tail = blocks.remainder();
    output.extend(tail.chunks_exact(2).map(|pixel| pixel[0]));
    Ok((output, (source.len() / 8) as u64, (tail.len() / 2) as u64))
}

/// Extracts the first channel of native YCbCr triples.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute_ycbcr(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 3)?;
    let mut blocks = source.chunks_exact(12);
    for input in blocks.by_ref() {
        let values = channel::<3, 0>(input);
        output.extend([
            i32x4_extract_lane::<0>(values) as u8,
            i32x4_extract_lane::<1>(values) as u8,
            i32x4_extract_lane::<2>(values) as u8,
            i32x4_extract_lane::<3>(values) as u8,
        ]);
    }
    let tail = blocks.remainder();
    output.extend(tail.chunks_exact(3).map(|pixel| pixel[0]));
    Ok((output, (source.len() / 12) as u64, (tail.len() / 3) as u64))
}
