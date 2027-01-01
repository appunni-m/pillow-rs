//! AVX2 native four-byte RGB luma arithmetic.

use super::{
    arch::*,
    common::{append_tail, output_for},
};
use crate::error::PilError;

/// Computes eight exact luma samples from a complete block.
///
/// # Safety
/// The caller must establish AVX2 and provide 32 readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "avx2")]
#[allow(unsafe_code)]
unsafe fn block(source: *const u8) -> __m128i {
    // SAFETY: the unaligned load reads exactly the provided complete block.
    unsafe {
        let pixels = _mm256_loadu_si256(source.cast());
        let mask = _mm256_set1_epi32(255);
        let red = _mm256_and_si256(pixels, mask);
        let green = _mm256_and_si256(_mm256_srli_epi32::<8>(pixels), mask);
        let blue = _mm256_and_si256(_mm256_srli_epi32::<16>(pixels), mask);
        let sum = _mm256_add_epi32(
            _mm256_add_epi32(
                _mm256_mullo_epi32(red, _mm256_set1_epi32(19595)),
                _mm256_mullo_epi32(green, _mm256_set1_epi32(38470)),
            ),
            _mm256_add_epi32(
                _mm256_mullo_epi32(blue, _mm256_set1_epi32(7471)),
                _mm256_set1_epi32(32768),
            ),
        );
        let luma = _mm256_srli_epi32::<16>(sum);
        let words = _mm_packs_epi32(
            _mm256_castsi256_si128(luma),
            _mm256_extracti128_si256::<1>(luma),
        );
        _mm_packus_epi16(words, _mm_setzero_si128())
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

/// Runs the AVX2 strategy on native four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
fn execute_four<const PREMULTIPLIED: bool>(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(32);
    for input in blocks.by_ref() {
        let mut straight = [0u8; 64];
        let input = if PREMULTIPLIED {
            super::common::straight_block(input, &mut straight)
        } else {
            input
        };
        // SAFETY: the module requires AVX2 and each block has eight pixels.
        let packed = unsafe { block(input.as_ptr()) };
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

/// Gathers eight RGB samples into dword lanes.
///
/// # Safety
/// The caller must establish AVX2 and provide 24 readable bytes. CHANNEL is 0..=2.
#[cfg(target_arch = "x86")]
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "avx2")]
#[allow(unsafe_code)]
unsafe fn rgb_channel<const CHANNEL: usize>(source: &[u8]) -> __m256i {
    // The caller provides eight complete RGB pixels.
    _mm256_setr_epi32(
        i32::from(source[CHANNEL]),
        i32::from(source[3 + CHANNEL]),
        i32::from(source[6 + CHANNEL]),
        i32::from(source[9 + CHANNEL]),
        i32::from(source[12 + CHANNEL]),
        i32::from(source[15 + CHANNEL]),
        i32::from(source[18 + CHANNEL]),
        i32::from(source[21 + CHANNEL]),
    )
}

/// Runs AVX2 on native three-byte pixels.
///
/// # Safety
/// AVX2 must be available for the calling process.
#[cfg(target_arch = "x86")]
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "avx2")]
#[allow(unsafe_code)]
pub(crate) unsafe fn execute_rgb(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 3)?;
    let mut blocks = source.chunks_exact(24);
    for input in blocks.by_ref() {
        // SAFETY: this function enables AVX2 and the chunk contains eight pixels.
        let packed = unsafe {
            let red = rgb_channel::<0>(input);
            let green = rgb_channel::<1>(input);
            let blue = rgb_channel::<2>(input);
            let sum = _mm256_add_epi32(
                _mm256_add_epi32(
                    _mm256_mullo_epi32(red, _mm256_set1_epi32(19595)),
                    _mm256_mullo_epi32(green, _mm256_set1_epi32(38470)),
                ),
                _mm256_add_epi32(
                    _mm256_mullo_epi32(blue, _mm256_set1_epi32(7471)),
                    _mm256_set1_epi32(32768),
                ),
            );
            let luma = _mm256_srli_epi32::<16>(sum);
            let words = _mm_packs_epi32(
                _mm256_castsi256_si128(luma),
                _mm256_extracti128_si256::<1>(luma),
            );
            _mm_packus_epi16(words, _mm_setzero_si128())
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

/// Converts eight CMYK pixels to exact luma.
///
/// # Safety
/// The caller must establish AVX2 and provide 32 readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "avx2")]
#[allow(unsafe_code)]
unsafe fn cmyk_block(source: *const u8) -> __m128i {
    // SAFETY: the unaligned load reads one complete eight-pixel block.
    unsafe {
        let pixels = _mm256_loadu_si256(source.cast());
        let mask = _mm256_set1_epi32(255);
        let cyan = _mm256_and_si256(pixels, mask);
        let magenta = _mm256_and_si256(_mm256_srli_epi32::<8>(pixels), mask);
        let yellow = _mm256_and_si256(_mm256_srli_epi32::<16>(pixels), mask);
        let black = _mm256_srli_epi32::<24>(pixels);
        let ink = _mm256_sub_epi32(mask, black);
        let convert = |channel| {
            let value = _mm256_add_epi32(_mm256_mullo_epi32(channel, ink), _mm256_set1_epi32(128));
            let rounded =
                _mm256_srli_epi32::<8>(_mm256_add_epi32(_mm256_srli_epi32::<8>(value), value));
            _mm256_sub_epi32(ink, rounded)
        };
        let red = convert(cyan);
        let green = convert(magenta);
        let blue = convert(yellow);
        let sum = _mm256_add_epi32(
            _mm256_add_epi32(
                _mm256_mullo_epi32(red, _mm256_set1_epi32(19595)),
                _mm256_mullo_epi32(green, _mm256_set1_epi32(38470)),
            ),
            _mm256_add_epi32(
                _mm256_mullo_epi32(blue, _mm256_set1_epi32(7471)),
                _mm256_set1_epi32(32768),
            ),
        );
        let luma = _mm256_srli_epi32::<16>(sum);
        let words = _mm_packs_epi32(
            _mm256_castsi256_si128(luma),
            _mm256_extracti128_si256::<1>(luma),
        );
        _mm_packus_epi16(words, _mm_setzero_si128())
    }
}

/// Runs the AVX2 CMYK strategy on native four-byte pixels.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute_cmyk(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = output_for(source, 4)?;
    let mut blocks = source.chunks_exact(32);
    for input in blocks.by_ref() {
        // SAFETY: AVX2 is statically available and each block contains eight pixels.
        let packed = unsafe { cmyk_block(input.as_ptr()) };
        let mut bytes = [0u8; 16];
        // SAFETY: the destination has room for eight packed bytes.
        unsafe { _mm_storel_epi64(bytes.as_mut_ptr().cast(), packed) };
        output.extend_from_slice(&bytes[..8]);
    }
    let tail = blocks.remainder();
    super::common::append_cmyk_tail(tail, &mut output);
    Ok((output, (source.len() / 32) as u64, (tail.len() / 4) as u64))
}
