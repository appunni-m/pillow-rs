//! AVX-512F scans for byte-pixel rows with exact edge-group refinement.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Scans complete 64-byte blocks, then the scalar byte tail.
///
/// # Safety
/// AVX-512F must be available. `BYTES_PER_PIXEL` must be one or three, the
/// row length must be a complete pixel extent, and the row must contain at
/// least 64 bytes.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) unsafe fn row_bounds<const BYTES_PER_PIXEL: usize>(
    row: &[u8],
) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes AVX-512F availability and the row extent.
    unsafe { row_bounds_avx512f::<BYTES_PER_PIXEL>(row) }
}

/// Target-feature leaf for one- and three-byte pixel rows.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn row_bounds_avx512f<const BYTES_PER_PIXEL: usize>(row: &[u8]) -> Option<(usize, usize)> {
    let pixels = row.len() / BYTES_PER_PIXEL;
    let vector_bytes = row.len() / 64 * 64;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_bytes).step_by(64) {
        // SAFETY: each block reads exactly 64 initialized bytes.
        let words = unsafe { arch::_mm512_loadu_si512(row.as_ptr().add(start).cast()) };
        // SAFETY: the comparison reads only the initialized register value.
        let active_groups = { arch::_mm512_cmpneq_epi32_mask(words, arch::_mm512_setzero_si512()) };
        if active_groups != 0 {
            let first_group = active_groups.trailing_zeros() as usize;
            let last_group = 15 - active_groups.leading_zeros() as usize;
            let first_start = start + first_group * 4;
            let last_start = start + last_group * 4;
            let first_byte = first_start
                + row[first_start..first_start + 4]
                    .iter()
                    .position(|&sample| sample != 0)
                    .expect("active AVX-512F dword contains a nonzero byte");
            let last_byte = last_start
                + row[last_start..last_start + 4]
                    .iter()
                    .rposition(|&sample| sample != 0)
                    .expect("active AVX-512F dword contains a nonzero byte");
            left = left.min(first_byte / BYTES_PER_PIXEL);
            right = right.max(last_byte / BYTES_PER_PIXEL);
        }
    }
    for (byte_offset, &sample) in row[vector_bytes..].iter().enumerate() {
        if sample != 0 {
            let pixel = (vector_bytes + byte_offset) / BYTES_PER_PIXEL;
            left = left.min(pixel);
            right = pixel;
        }
    }
    (left <= right).then_some((left, right))
}
