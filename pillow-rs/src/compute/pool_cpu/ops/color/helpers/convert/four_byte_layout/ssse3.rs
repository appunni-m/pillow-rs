//! SSSE3 native four-byte to packed RGB conversion.

use super::{dimensions, finish};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{RgbImage, RgbaImage};
#[cfg(target_arch = "x86")]
use std::arch::x86::{
    _mm_loadu_si128, _mm_or_si128, _mm_setr_epi8, _mm_shuffle_epi8, _mm_slli_si128, _mm_srli_si128,
    _mm_storeu_si128,
};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    _mm_loadu_si128, _mm_or_si128, _mm_setr_epi8, _mm_shuffle_epi8, _mm_slli_si128, _mm_srli_si128,
    _mm_storeu_si128,
};

/// Packs complete blocks using the selected SSSE3 strategy.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(
    source: &RgbaImage,
    mode: &'static str,
) -> Result<(RgbImage, u64, usize), PilError> {
    let pixels = dimensions(source, mode)?;
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let mut output = try_buffer_with_capacity(dims.total_bytes())?;
    let mut blocks = source.as_raw().chunks_exact(64);
    for input in blocks.by_ref() {
        // SAFETY: the selected strategy establishes SSSE3 and input holds 64 bytes.
        let packed = unsafe { pack(input.as_ptr()) };
        output.extend_from_slice(&packed);
    }
    for pixel in blocks.remainder().chunks_exact(4) {
        output.extend_from_slice(&pixel[..3]);
    }
    finish(source, output, mode, (pixels / 16) as u64)
}

/// Packs sixteen four-byte pixels into forty-eight bytes.
///
/// # Safety
/// The caller establishes SSSE3 and provides 64 readable bytes.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[target_feature(enable = "ssse3")]
#[allow(unsafe_code)]
unsafe fn pack(source: *const u8) -> [u8; 48] {
    // SAFETY: the four loads and three stores are within complete buffers.
    unsafe {
        let lanes = _mm_setr_epi8(0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, -1, -1, -1, -1);
        let a = _mm_shuffle_epi8(_mm_loadu_si128(source.cast()), lanes);
        let b = _mm_shuffle_epi8(_mm_loadu_si128(source.add(16).cast()), lanes);
        let c = _mm_shuffle_epi8(_mm_loadu_si128(source.add(32).cast()), lanes);
        let d = _mm_shuffle_epi8(_mm_loadu_si128(source.add(48).cast()), lanes);
        let first = _mm_or_si128(a, _mm_slli_si128::<12>(b));
        let second = _mm_or_si128(_mm_srli_si128::<4>(b), _mm_slli_si128::<8>(c));
        let third = _mm_or_si128(_mm_srli_si128::<8>(c), _mm_slli_si128::<4>(d));
        let mut result = [0u8; 48];
        _mm_storeu_si128(result.as_mut_ptr().cast(), first);
        _mm_storeu_si128(result.as_mut_ptr().add(16).cast(), second);
        _mm_storeu_si128(result.as_mut_ptr().add(32).cast(), third);
        result
    }
}
