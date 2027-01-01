//! SSSE3 byte-shuffle extraction with exact native RGB luma arithmetic.

use super::{
    arch::*,
    common::{append_tail, output_for},
    sse2::{cmyk_luma, luma_u16},
};
use crate::error::PilError;

/// Extracts one channel from sixteen complete four-byte pixels.
///
/// # Safety
/// The caller must establish SSSE3 and provide 64 readable bytes. CHANNEL
/// must be 0, 1, 2, or 3.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "ssse3")]
#[allow(unsafe_code)]
unsafe fn channel<const CHANNEL: i8>(source: *const u8) -> __m128i {
    // SAFETY: the caller supplies four complete unaligned 16-byte loads.
    unsafe {
        let select = _mm_setr_epi8(
            CHANNEL,
            CHANNEL + 4,
            CHANNEL + 8,
            CHANNEL + 12,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
            -1,
        );
        let a = _mm_shuffle_epi8(_mm_loadu_si128(source.cast()), select);
        let b = _mm_shuffle_epi8(_mm_loadu_si128(source.add(16).cast()), select);
        let c = _mm_shuffle_epi8(_mm_loadu_si128(source.add(32).cast()), select);
        let d = _mm_shuffle_epi8(_mm_loadu_si128(source.add(48).cast()), select);
        _mm_or_si128(
            _mm_or_si128(a, _mm_slli_si128::<4>(b)),
            _mm_or_si128(_mm_slli_si128::<8>(c), _mm_slli_si128::<12>(d)),
        )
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

/// Runs the SSSE3 strategy on native four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
fn execute_four<const PREMULTIPLIED: bool>(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(64);
    for block in blocks.by_ref() {
        let mut straight = [0u8; 64];
        let block = if PREMULTIPLIED {
            super::common::straight_block(block, &mut straight)
        } else {
            block
        };
        // SAFETY: the module requires SSSE3 and each block has sixteen pixels.
        let packed = unsafe {
            let red = channel::<0>(block.as_ptr());
            let green = channel::<1>(block.as_ptr());
            let blue = channel::<2>(block.as_ptr());
            let zero = _mm_setzero_si128();
            let low = luma_u16(
                _mm_unpacklo_epi8(red, zero),
                _mm_unpacklo_epi8(green, zero),
                _mm_unpacklo_epi8(blue, zero),
            );
            let high = luma_u16(
                _mm_unpackhi_epi8(red, zero),
                _mm_unpackhi_epi8(green, zero),
                _mm_unpackhi_epi8(blue, zero),
            );
            _mm_packus_epi16(low, high)
        };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for the sixteen packed bytes.
        unsafe { _mm_storeu_si128(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes);
    }
    let tail = blocks.remainder();
    if PREMULTIPLIED {
        super::common::append_premultiplied_tail(tail, &mut output);
    } else {
        append_tail(tail, &mut output);
    }
    Ok((output, (source.len() / 64) as u64, (tail.len() / 4) as u64))
}

/// Gathers sixteen RGB channel bytes from a complete 48-byte block.
///
/// # Safety
/// The caller must establish SSSE3 and provide 48 readable bytes. CHANNEL is 0..=2.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "ssse3")]
#[allow(unsafe_code)]
unsafe fn rgb_channel<const CHANNEL: usize>(source: *const u8) -> __m128i {
    // SAFETY: each load is within the caller's complete 48-byte block.
    unsafe {
        let mut selected = _mm_setzero_si128();
        for block in 0..3 {
            let input = _mm_loadu_si128(source.add(block * 16).cast());
            let mask = _mm_loadu_si128(RGB_SELECTORS[CHANNEL][block].as_ptr().cast());
            selected = _mm_or_si128(selected, _mm_shuffle_epi8(input, mask));
        }
        selected
    }
}

/// Runs the SSSE3 strategy on native three-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute_rgb(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 3)?;
    let mut blocks = source.chunks_exact(48);
    for input in blocks.by_ref() {
        // SAFETY: SSSE3 is statically available and each block has sixteen pixels.
        let packed = unsafe {
            let red = rgb_channel::<0>(input.as_ptr());
            let green = rgb_channel::<1>(input.as_ptr());
            let blue = rgb_channel::<2>(input.as_ptr());
            let zero = _mm_setzero_si128();
            let low = luma_u16(
                _mm_unpacklo_epi8(red, zero),
                _mm_unpacklo_epi8(green, zero),
                _mm_unpacklo_epi8(blue, zero),
            );
            let high = luma_u16(
                _mm_unpackhi_epi8(red, zero),
                _mm_unpackhi_epi8(green, zero),
                _mm_unpackhi_epi8(blue, zero),
            );
            _mm_packus_epi16(low, high)
        };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for all sixteen packed bytes.
        unsafe { _mm_storeu_si128(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes);
    }
    let tail = blocks.remainder();
    super::common::append_rgb_tail(tail, &mut output);
    Ok((output, (source.len() / 48) as u64, (tail.len() / 3) as u64))
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
const fn rgb_selectors() -> [[[i8; 16]; 3]; 3] {
    let mut selectors = [[[-1; 16]; 3]; 3];
    let mut channel = 0;
    while channel < 3 {
        let mut lane = 0;
        while lane < 16 {
            let index = lane * 3 + channel;
            selectors[channel][index / 16][lane] = (index % 16) as i8;
            lane += 1;
        }
        channel += 1;
    }
    selectors
}

const RGB_SELECTORS: [[[i8; 16]; 3]; 3] = rgb_selectors();

/// Runs the SSSE3 CMYK strategy on native four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute_cmyk(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(64);
    for input in blocks.by_ref() {
        // SAFETY: SSSE3 is statically available and each block contains sixteen pixels.
        let packed = unsafe {
            let cyan = channel::<0>(input.as_ptr());
            let magenta = channel::<1>(input.as_ptr());
            let yellow = channel::<2>(input.as_ptr());
            let black = channel::<3>(input.as_ptr());
            let zero = _mm_setzero_si128();
            let low = cmyk_luma(
                _mm_unpacklo_epi8(cyan, zero),
                _mm_unpacklo_epi8(magenta, zero),
                _mm_unpacklo_epi8(yellow, zero),
                _mm_unpacklo_epi8(black, zero),
            );
            let high = cmyk_luma(
                _mm_unpackhi_epi8(cyan, zero),
                _mm_unpackhi_epi8(magenta, zero),
                _mm_unpackhi_epi8(yellow, zero),
                _mm_unpackhi_epi8(black, zero),
            );
            _mm_packus_epi16(low, high)
        };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for sixteen packed bytes.
        unsafe { _mm_storeu_si128(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes);
    }
    let tail = blocks.remainder();
    super::common::append_cmyk_tail(tail, &mut output);
    Ok((output, (source.len() / 64) as u64, (tail.len() / 4) as u64))
}
