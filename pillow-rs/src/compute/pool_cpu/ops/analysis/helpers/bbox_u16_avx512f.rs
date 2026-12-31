//! AVX-512F native-u16 row scans for exact-mode GetBBox strategies.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Scans LA16 pixels in complete 64-byte blocks, then the scalar tail.
///
/// # Safety
/// AVX-512F must be available. The row must contain two u16 samples per pixel
/// and have at least sixteen pixels.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn luma_a16_row_bounds(row: &[u16], alpha_only: bool) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes AVX-512F availability and the row extent.
    unsafe { luma_a16_row_bounds_avx512f(row, alpha_only) }
}

/// Scans RGBA16 pixels in complete 64-byte blocks, then the scalar tail.
///
/// # Safety
/// AVX-512F must be available. The row must contain four u16 samples per pixel
/// and have at least eight pixels.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn rgba16_row_bounds(row: &[u16], alpha_only: bool) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes AVX-512F availability and the row extent.
    unsafe { rgba16_row_bounds_avx512f(row, alpha_only) }
}

/// Target-feature leaf for two-u16 LA16 pixels.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn luma_a16_row_bounds_avx512f(row: &[u16], alpha_only: bool) -> Option<(usize, usize)> {
    let pixels = row.len() / 2;
    let vector_pixels = pixels / 16 * 16;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_pixels).step_by(16) {
        // SAFETY: each block reads sixteen complete two-sample pixels.
        let packed = unsafe { arch::_mm512_loadu_si512(row.as_ptr().add(start * 2).cast()) };
        let selected = if alpha_only {
            // Each dword stores [luma, alpha] in native x86 little-endian order.
            arch::_mm512_srli_epi32::<16>(packed)
        } else {
            packed
        };
        // SAFETY: comparison reads only the initialized register value.
        let active = { arch::_mm512_cmpneq_epi32_mask(selected, arch::_mm512_setzero_si512()) };
        if active != 0 {
            left = left.min(start + active.trailing_zeros() as usize);
            right = right.max(start + 15 - active.leading_zeros() as usize);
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

/// Target-feature leaf for four-u16 RGBA16 pixels.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn rgba16_row_bounds_avx512f(row: &[u16], alpha_only: bool) -> Option<(usize, usize)> {
    let pixels = row.len() / 4;
    let vector_pixels = pixels / 8 * 8;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_pixels).step_by(8) {
        // SAFETY: each block reads eight complete four-sample pixels.
        let packed = unsafe { arch::_mm512_loadu_si512(row.as_ptr().add(start * 4).cast()) };
        let selected = if alpha_only {
            // Alpha is the high u16 sample in each native 64-bit pixel.
            arch::_mm512_srli_epi64::<48>(packed)
        } else {
            packed
        };
        // SAFETY: comparison reads only the initialized register value.
        let active = { arch::_mm512_cmpneq_epi64_mask(selected, arch::_mm512_setzero_si512()) };
        if active != 0 {
            left = left.min(start + active.trailing_zeros() as usize);
            right = right.max(start + 7 - active.leading_zeros() as usize);
        }
    }
    for pixel in vector_pixels..pixels {
        let offset = pixel * 4;
        let active = if alpha_only {
            row[offset + 3] != 0
        } else {
            row[offset..offset + 4].iter().any(|&sample| sample != 0)
        };
        if active {
            left = left.min(pixel);
            right = pixel;
        }
    }
    (left <= right).then_some((left, right))
}
