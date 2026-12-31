//! AVX-512F scans for two-byte pixel rows, with exact edge-pair refinement.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Scans 32 two-byte pixels per block, then the scalar tail.
///
/// # Safety
/// AVX-512F must be available. The row length must be even and at least 64
/// bytes; alpha is stored in the second byte of each pixel.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) unsafe fn row_bounds(row: &[u8], alpha_only: bool) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes AVX-512F availability and the row extent.
    unsafe { row_bounds_avx512f(row, alpha_only) }
}

/// Target-feature leaf for exact two-byte pixel rows.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn row_bounds_avx512f(row: &[u8], alpha_only: bool) -> Option<(usize, usize)> {
    let pixels = row.len() / 2;
    let vector_pixels = pixels / 32 * 32;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_pixels).step_by(32) {
        // SAFETY: each block reads exactly 32 complete two-byte pixels.
        let words = unsafe { arch::_mm512_loadu_si512(row.as_ptr().add(start * 2).cast()) };
        let (first_lane, second_lane) = if alpha_only {
            // Each dword stores two pixels; these masks select their alpha bytes.
            {
                (
                    arch::_mm512_and_si512(words, arch::_mm512_set1_epi32(0x0000_ff00)),
                    arch::_mm512_and_si512(words, arch::_mm512_set1_epi32(-16_777_216)),
                )
            }
        } else {
            // Separate low/high u16 words so each dword marks two pixels.
            {
                (
                    arch::_mm512_and_si512(words, arch::_mm512_set1_epi32(0x0000_ffff)),
                    arch::_mm512_srli_epi32::<16>(words),
                )
            }
        };
        // SAFETY: both comparisons use initialized vector values.
        let first_active =
            { arch::_mm512_cmpneq_epi32_mask(first_lane, arch::_mm512_setzero_si512()) };
        // SAFETY: both comparisons use initialized vector values.
        let second_active =
            { arch::_mm512_cmpneq_epi32_mask(second_lane, arch::_mm512_setzero_si512()) };
        let active_pairs = u32::from(first_active | second_active);
        if active_pairs != 0 {
            let first_pair = active_pairs.trailing_zeros() as usize;
            let last_pair = 31 - active_pairs.leading_zeros() as usize;
            let first_pixel = start + first_pair * 2;
            let last_pixel = start + last_pair * 2 + 1;
            let pixel_is_active = |pixel: usize| {
                let offset = pixel * 2;
                if alpha_only {
                    row[offset + 1] != 0
                } else {
                    row[offset] != 0 || row[offset + 1] != 0
                }
            };
            let first = if pixel_is_active(first_pixel) {
                first_pixel
            } else {
                first_pixel + 1
            };
            let last = if pixel_is_active(last_pixel) {
                last_pixel
            } else {
                last_pixel - 1
            };
            left = left.min(first);
            right = right.max(last);
        }
    }
    for pixel in vector_pixels..pixels {
        let offset = pixel * 2;
        let active = if alpha_only {
            row[offset + 1] != 0
        } else {
            row[offset] != 0 || row[offset + 1] != 0
        };
        if active {
            left = left.min(pixel);
            right = pixel;
        }
    }
    (left <= right).then_some((left, right))
}
