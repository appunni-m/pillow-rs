//! SSE2 premultiplication of native RGBA bytes.

use super::super::helpers::premultiply;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};
#[cfg(target_arch = "x86")]
use std::arch::x86::{
    _mm_add_epi16, _mm_and_si128, _mm_andnot_si128, _mm_loadu_si128, _mm_mullo_epi16, _mm_or_si128,
    _mm_packus_epi16, _mm_set1_epi16, _mm_set1_epi32, _mm_setzero_si128, _mm_shufflehi_epi16,
    _mm_shufflelo_epi16, _mm_srli_epi16, _mm_storeu_si128, _mm_unpackhi_epi8, _mm_unpacklo_epi8,
};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    _mm_add_epi16, _mm_and_si128, _mm_andnot_si128, _mm_loadu_si128, _mm_mullo_epi16, _mm_or_si128,
    _mm_packus_epi16, _mm_set1_epi16, _mm_set1_epi32, _mm_setzero_si128, _mm_shufflehi_epi16,
    _mm_shufflelo_epi16, _mm_srli_epi16, _mm_storeu_si128, _mm_unpackhi_epi8, _mm_unpacklo_epi8,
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
/// Requires SSE2 and sixteen readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "sse2")]
#[allow(unsafe_code)]
unsafe fn block(source: *const u8) -> [u8; 16] {
    // SAFETY: the caller provides one complete unaligned vector.
    unsafe {
        let input = _mm_loadu_si128(source.cast());
        let zero = _mm_setzero_si128();
        let scale = |words| {
            let alpha = _mm_shufflehi_epi16::<255>(_mm_shufflelo_epi16::<255>(words));
            let value = _mm_add_epi16(_mm_mullo_epi16(words, alpha), _mm_set1_epi16(128));
            _mm_srli_epi16::<8>(_mm_add_epi16(value, _mm_srli_epi16::<8>(value)))
        };
        let low = scale(_mm_unpacklo_epi8(input, zero));
        let high = scale(_mm_unpackhi_epi8(input, zero));
        let scaled = _mm_packus_epi16(low, high);
        let mask = _mm_set1_epi32(0xff00_0000u32 as i32);
        let result = _mm_or_si128(_mm_andnot_si128(mask, scaled), _mm_and_si128(mask, input));
        let mut bytes = [0u8; 16];
        _mm_storeu_si128(bytes.as_mut_ptr().cast(), result);
        bytes
    }
}
