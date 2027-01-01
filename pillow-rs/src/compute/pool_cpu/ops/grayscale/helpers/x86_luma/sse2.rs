//! SSE2 extraction and exact Pillow RGB luma arithmetic.

use super::arch::{
    __m128i, _mm_add_epi16, _mm_and_si128, _mm_loadu_si128, _mm_mullo_epi16, _mm_packs_epi32,
    _mm_packus_epi16, _mm_set1_epi16, _mm_set1_epi32, _mm_setr_epi16, _mm_setzero_si128,
    _mm_srli_epi16, _mm_srli_epi32, _mm_storel_epi64, _mm_sub_epi16,
};
use super::common::{append_tail, output_for};
use crate::error::PilError;

/// Computes eight luma values from zero-extended byte channels.
///
/// # Safety
/// The caller must establish SSE2 support.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
pub(crate) unsafe fn luma_u16(red: __m128i, green: __m128i, blue: __m128i) -> __m128i {
    // The biased residual is in 2933..=62603. The base plus carry fits u16.
    let base = _mm_add_epi16(
        _mm_add_epi16(
            _mm_mullo_epi16(red, _mm_set1_epi16(77)),
            _mm_mullo_epi16(green, _mm_set1_epi16(150)),
        ),
        _mm_mullo_epi16(blue, _mm_set1_epi16(29)),
    );
    let residual = _mm_add_epi16(
        _mm_sub_epi16(
            _mm_add_epi16(
                _mm_mullo_epi16(green, _mm_set1_epi16(70)),
                _mm_mullo_epi16(blue, _mm_set1_epi16(47)),
            ),
            _mm_mullo_epi16(red, _mm_set1_epi16(117)),
        ),
        _mm_set1_epi16(i16::MIN),
    );
    _mm_srli_epi16::<8>(_mm_add_epi16(base, _mm_srli_epi16::<8>(residual)))
}

/// Extracts one channel from eight complete four-byte pixels.
///
/// # Safety
/// The caller must establish SSE2 and provide 32 readable bytes. SHIFT is
/// 0, 8, 16, or 24.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
pub(crate) unsafe fn channel<const SHIFT: i32>(source: *const u8) -> __m128i {
    // SAFETY: both unaligned loads are within the complete 32-byte block.
    unsafe {
        let mask = _mm_set1_epi32(255);
        let first = _mm_and_si128(
            _mm_srli_epi32::<SHIFT>(_mm_loadu_si128(source.cast())),
            mask,
        );
        let second = _mm_and_si128(
            _mm_srli_epi32::<SHIFT>(_mm_loadu_si128(source.add(16).cast())),
            mask,
        );
        _mm_packs_epi32(first, second)
    }
}

/// Runs the selected strategy on straight four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    execute_four::<false>(source)
}

/// Runs the selected strategy on premultiplied four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute_premultiplied(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    execute_four::<true>(source)
}

/// Runs the SSE2 strategy on native four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
fn execute_four<const PREMULTIPLIED: bool>(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(32);
    for block in blocks.by_ref() {
        let mut straight = [0u8; 64];
        let block = if PREMULTIPLIED {
            super::common::straight_block(block, &mut straight)
        } else {
            block
        };
        // SAFETY: the module requires SSE2 and each block has eight pixels.
        let packed = unsafe {
            let red = channel::<0>(block.as_ptr());
            let green = channel::<8>(block.as_ptr());
            let blue = channel::<16>(block.as_ptr());
            _mm_packus_epi16(luma_u16(red, green, blue), _mm_setzero_si128())
        };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for the eight packed bytes.
        unsafe { _mm_storel_epi64(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes[..8]);
    }
    let tail = blocks.remainder();
    if PREMULTIPLIED {
        super::common::append_premultiplied_tail(tail, &mut output);
    } else {
        append_tail(tail, &mut output);
    }
    Ok((output, (source.len() / 32) as u64, (tail.len() / 4) as u64))
}

/// Runs the SSE2 strategy on native three-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute_rgb(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 3)?;
    let mut blocks = source.chunks_exact(24);
    for input in blocks.by_ref() {
        // SAFETY: SSE2 is statically available and the block has eight RGB pixels.
        let packed = unsafe {
            let red = rgb_channel::<0>(input);
            let green = rgb_channel::<1>(input);
            let blue = rgb_channel::<2>(input);
            _mm_packus_epi16(luma_u16(red, green, blue), _mm_setzero_si128())
        };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for the eight packed bytes.
        unsafe { _mm_storel_epi64(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes[..8]);
    }
    let tail = blocks.remainder();
    super::common::append_rgb_tail(tail, &mut output);
    Ok((output, (source.len() / 24) as u64, (tail.len() / 3) as u64))
}

/// Gathers one channel from eight RGB pixels for SSE2 arithmetic.
///
/// # Safety
/// The caller must establish SSE2 and provide 24 readable bytes. CHANNEL is 0..=2.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn rgb_channel<const CHANNEL: usize>(source: &[u8]) -> __m128i {
    // The block contains eight complete pixels and CHANNEL is constant.
    _mm_setr_epi16(
        i16::from(source[CHANNEL]),
        i16::from(source[3 + CHANNEL]),
        i16::from(source[6 + CHANNEL]),
        i16::from(source[9 + CHANNEL]),
        i16::from(source[12 + CHANNEL]),
        i16::from(source[15 + CHANNEL]),
        i16::from(source[18 + CHANNEL]),
        i16::from(source[21 + CHANNEL]),
    )
}

/// Converts eight native CMYK samples with exact byte rounding.
///
/// # Safety
/// The caller must establish SSE2 and provide sixteen-bit lanes in 0..=255.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
pub(super) unsafe fn cmyk_luma(
    cyan: __m128i,
    magenta: __m128i,
    yellow: __m128i,
    black: __m128i,
) -> __m128i {
    // SAFETY: the caller establishes SSE2; all arithmetic is on bounded lanes.
    unsafe {
        let ink = _mm_sub_epi16(_mm_set1_epi16(255), black);
        let convert = |channel| {
            let value = _mm_add_epi16(_mm_mullo_epi16(channel, ink), _mm_set1_epi16(128));
            let rounded = _mm_srli_epi16::<8>(_mm_add_epi16(_mm_srli_epi16::<8>(value), value));
            _mm_sub_epi16(ink, rounded)
        };
        luma_u16(convert(cyan), convert(magenta), convert(yellow))
    }
}

/// Runs the SSE2 CMYK strategy on native four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute_cmyk(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(32);
    for input in blocks.by_ref() {
        // SAFETY: SSE2 is statically available and the block contains eight pixels.
        let packed = unsafe {
            let cyan = channel::<0>(input.as_ptr());
            let magenta = channel::<8>(input.as_ptr());
            let yellow = channel::<16>(input.as_ptr());
            let black = channel::<24>(input.as_ptr());
            _mm_packus_epi16(cmyk_luma(cyan, magenta, yellow, black), _mm_setzero_si128())
        };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for eight packed bytes.
        unsafe { _mm_storel_epi64(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes[..8]);
    }
    let tail = blocks.remainder();
    super::common::append_cmyk_tail(tail, &mut output);
    Ok((output, (source.len() / 32) as u64, (tail.len() / 4) as u64))
}
