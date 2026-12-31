//! SSE2 channel extraction for interleaved two- and four-byte pixels.

use crate::error::PilError;

#[cfg(target_arch = "x86")]
use core::arch::x86::{
    __m128i, _mm_and_si128, _mm_loadu_si128, _mm_packs_epi32, _mm_packus_epi16, _mm_set1_epi16,
    _mm_set1_epi32, _mm_srli_epi16, _mm_srli_epi32, _mm_storeu_si128,
};
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::{
    __m128i, _mm_and_si128, _mm_loadu_si128, _mm_packs_epi32, _mm_packus_epi16, _mm_set1_epi16,
    _mm_set1_epi32, _mm_srli_epi16, _mm_srli_epi32, _mm_storeu_si128,
};

const PIXELS_PER_BLOCK: usize = 16;

/// Extracts one native byte lane with packed SSE2 operations and a scalar tail.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn extract_interleaved_channel_into(
    source: &[u8],
    output: &mut [u8],
    channels: usize,
    channel: usize,
) -> Result<(u64, u64), PilError> {
    if !matches!(channels, 2 | 4) || channel >= channels || source.len() % channels != 0 {
        return Err(PilError::InternalError(
            "SSE2 channel gather has an invalid source layout".into(),
        ));
    }
    let pixel_count = source.len() / channels;
    if output.len() != pixel_count {
        return Err(PilError::InternalError(
            "SSE2 channel gather output length mismatch".into(),
        ));
    }

    let vector_pixels = pixel_count / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    // SAFETY: this module is compiled only when the target guarantees SSE2;
    // lengths and channel bounds were validated above, and source/output are
    // distinct safe borrows. Each loop reads and writes one complete block.
    unsafe {
        gather_vectors(
            source.as_ptr(),
            output.as_mut_ptr(),
            vector_pixels,
            channels,
            channel,
        )?;
    }
    for pixel in vector_pixels..pixel_count {
        output[pixel] = source[pixel * channels + channel];
    }

    Ok((
        (vector_pixels / PIXELS_PER_BLOCK) as u64,
        (pixel_count - vector_pixels) as u64,
    ))
}

/// # Safety
///
/// Requires SSE2, non-overlapping valid buffers, and a validated 2- or 4-byte
/// pixel layout with an in-range channel and whole-pixel source length.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn gather_vectors(
    source: *const u8,
    output: *mut u8,
    vector_pixels: usize,
    channels: usize,
    channel: usize,
) -> Result<(), PilError> {
    match channels {
        2 => match channel {
            0 => {
                // SAFETY: the enclosing contract validates layout and SSE2.
                unsafe { gather_two::<0>(source, output, vector_pixels) }
            }
            1 => {
                // SAFETY: the enclosing contract validates layout and SSE2.
                unsafe { gather_two::<1>(source, output, vector_pixels) }
            }
            _ => Err(invalid_channel()),
        },
        4 => match channel {
            0 => {
                // SAFETY: the enclosing contract validates layout and SSE2.
                unsafe { gather_four::<0>(source, output, vector_pixels) }
            }
            1 => {
                // SAFETY: the enclosing contract validates layout and SSE2.
                unsafe { gather_four::<8>(source, output, vector_pixels) }
            }
            2 => {
                // SAFETY: the enclosing contract validates layout and SSE2.
                unsafe { gather_four::<16>(source, output, vector_pixels) }
            }
            3 => {
                // SAFETY: the enclosing contract validates layout and SSE2.
                unsafe { gather_four::<24>(source, output, vector_pixels) }
            }
            _ => Err(invalid_channel()),
        },
        _ => Err(invalid_channel()),
    }
}

/// # Safety
///
/// Requires SSE2 and valid buffers for `vector_pixels` complete two-byte
/// pixels, with non-overlapping input and output regions.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn gather_two<const CHANNEL: usize>(
    source: *const u8,
    output: *mut u8,
    vector_pixels: usize,
) -> Result<(), PilError> {
    // SAFETY: this function enables SSE2; a complete block has 32 readable
    // source bytes and 16 writable output bytes under its validated contract.
    unsafe {
        let mask = _mm_set1_epi16(0x00ff);
        for pixel in (0..vector_pixels).step_by(PIXELS_PER_BLOCK) {
            let block = source.add(pixel * 2);
            let first = _mm_loadu_si128(block.cast::<__m128i>());
            let second = _mm_loadu_si128(block.add(16).cast::<__m128i>());
            let first = if CHANNEL == 0 {
                _mm_and_si128(first, mask)
            } else {
                _mm_srli_epi16::<8>(first)
            };
            let second = if CHANNEL == 0 {
                _mm_and_si128(second, mask)
            } else {
                _mm_srli_epi16::<8>(second)
            };
            _mm_storeu_si128(
                output.add(pixel).cast::<__m128i>(),
                _mm_packus_epi16(first, second),
            );
        }
    }
    Ok(())
}

/// # Safety
///
/// Requires SSE2 and valid buffers for `vector_pixels` complete four-byte
/// pixels, with non-overlapping input and output regions. `SHIFT` is 0, 8, 16,
/// or 24, selecting one byte from each 32-bit pixel.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn gather_four<const SHIFT: i32>(
    source: *const u8,
    output: *mut u8,
    vector_pixels: usize,
) -> Result<(), PilError> {
    // SAFETY: this function enables SSE2; a complete block has 64 readable
    // source bytes and 16 writable output bytes under its validated contract.
    unsafe {
        let mask = _mm_set1_epi32(0x0000_00ff);
        for pixel in (0..vector_pixels).step_by(PIXELS_PER_BLOCK) {
            let block = source.add(pixel * 4);
            let first = _mm_loadu_si128(block.cast::<__m128i>());
            let second = _mm_loadu_si128(block.add(16).cast::<__m128i>());
            let third = _mm_loadu_si128(block.add(32).cast::<__m128i>());
            let fourth = _mm_loadu_si128(block.add(48).cast::<__m128i>());
            let first = _mm_and_si128(_mm_srli_epi32::<SHIFT>(first), mask);
            let second = _mm_and_si128(_mm_srli_epi32::<SHIFT>(second), mask);
            let third = _mm_and_si128(_mm_srli_epi32::<SHIFT>(third), mask);
            let fourth = _mm_and_si128(_mm_srli_epi32::<SHIFT>(fourth), mask);
            let first_pair = _mm_packs_epi32(first, second);
            let second_pair = _mm_packs_epi32(third, fourth);
            _mm_storeu_si128(
                output.add(pixel).cast::<__m128i>(),
                _mm_packus_epi16(first_pair, second_pair),
            );
        }
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn invalid_channel() -> PilError {
    PilError::InternalError("SSE2 channel gather has an invalid channel".into())
}
