//! Original native YCbCr deinterleave, without a leaf feature probe.

use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
/// # Safety
/// The prepared strategy must establish SSE2 and SSSE3. The kernel bounds every load
/// by complete source triples and initializes output before exposing its length.
#[allow(unsafe_code)]
#[target_feature(enable = "ssse3")]
pub(crate) unsafe fn execute(source: &[u8]) -> Result<(Vec<u8>, u64, u64), PilError> {
    use arch::{_mm_loadu_si128, _mm_or_si128, _mm_setr_epi8, _mm_shuffle_epi8, _mm_storeu_si128};
    #[cfg(target_arch = "x86")]
    use core::arch::x86 as arch;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64 as arch;

    const LANES: usize = 16;
    let pixel_count = source.len() / 3;
    let vector_pixels = pixel_count / LANES * LANES;
    let mut output = Vec::<u8>::new();
    output
        .try_reserve_exact(pixel_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;

    // SAFETY: the prepared strategy established SSSE3 support. Each loop reads three consecutive
    // sixteen-byte ranges for sixteen complete three-byte pixels. The final
    // load ends at or before source.len(), and the store initializes exactly
    // sixteen bytes within the output capacity.
    unsafe {
        let from_first = _mm_setr_epi8(0, 3, 6, 9, 12, 15, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1);
        let from_second =
            _mm_setr_epi8(-1, -1, -1, -1, -1, -1, 2, 5, 8, 11, 14, -1, -1, -1, -1, -1);
        let from_third = _mm_setr_epi8(-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 1, 4, 7, 10, 13);
        for pixel in (0..vector_pixels).step_by(LANES) {
            let offset = pixel * 3;
            let first = _mm_loadu_si128(source.as_ptr().add(offset).cast());
            let second = _mm_loadu_si128(source.as_ptr().add(offset + 16).cast());
            let third = _mm_loadu_si128(source.as_ptr().add(offset + 32).cast());
            let y0 = _mm_shuffle_epi8(first, from_first);
            let y1 = _mm_shuffle_epi8(second, from_second);
            let y2 = _mm_shuffle_epi8(third, from_third);
            let y = _mm_or_si128(_mm_or_si128(y0, y1), y2);
            _mm_storeu_si128(output.as_mut_ptr().add(pixel).cast(), y);
        }
        output.set_len(vector_pixels);
    }

    for pixel in vector_pixels..pixel_count {
        output.push(source[pixel * 3]);
    }
    debug_assert_eq!(output.len(), pixel_count);
    Ok((
        output,
        (vector_pixels / LANES) as u64,
        (pixel_count - vector_pixels) as u64,
    ))
}
