//! AVX-512F dword row scans used by exact-mode GetBBox strategies.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// TODO(pillow-rs#3ptb): verify output/fault parity, selection/fallback
// receipts, and complete-call latency for the six declared four-byte modes.

/// Scans complete AVX-512F dword blocks, then the row's scalar tail.
///
/// # Safety
/// AVX-512F must be available. The row must be at least 64 bytes, its length
/// must be divisible by four, and every vector load must stay within it.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) unsafe fn row_bounds(row: &[u8], alpha_only: bool) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes this function's AVX-512F and row-shape
    // preconditions before entering the target-feature leaf.
    unsafe { row_bounds_avx512f(row, alpha_only) }
}

/// Target-feature leaf for exact four-byte row scans.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn row_bounds_avx512f(row: &[u8], alpha_only: bool) -> Option<(usize, usize)> {
    let pixels = row.len() / 4;
    let vector_pixels = pixels / 16 * 16;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_pixels).step_by(16) {
        // SAFETY: each iteration reads exactly sixteen complete dword pixels.
        let words = unsafe { arch::_mm512_loadu_si512(row.as_ptr().add(start * 4).cast()) };
        let compared = if alpha_only {
            // The fourth byte is the alpha lane in the two admitted modes.
            // SAFETY: the instruction operates on the initialized register value.
            arch::_mm512_srli_epi32::<24>(words)
        } else {
            words
        };
        // SAFETY: the comparison reads only initialized register values.
        let active = { arch::_mm512_cmpneq_epi32_mask(compared, arch::_mm512_setzero_si512()) };
        if active != 0 {
            let first = active.trailing_zeros() as usize;
            let last = 15 - active.leading_zeros() as usize;
            left = left.min(start + first);
            right = right.max(start + last);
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
