//! AVX-512F packed native-u16 row scans for arbitrary sample groupings.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Scans u16 samples in 32-sample blocks and refines the edge dwords.
///
/// # Safety
/// AVX-512F must be available. `CHANNELS` must be one or three, and the row
/// must contain complete pixels and at least 32 samples.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) unsafe fn row_bounds<const CHANNELS: usize>(row: &[u16]) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes AVX-512F availability and the row extent.
    unsafe { row_bounds_avx512f::<CHANNELS>(row) }
}

/// Target-feature leaf for one- and three-u16 pixel rows.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn row_bounds_avx512f<const CHANNELS: usize>(row: &[u16]) -> Option<(usize, usize)> {
    let pixels = row.len() / CHANNELS;
    let vector_samples = row.len() / 32 * 32;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_samples).step_by(32) {
        // SAFETY: each iteration reads exactly 32 initialized u16 samples.
        let packed = unsafe { arch::_mm512_loadu_si512(row.as_ptr().add(start).cast()) };
        // SAFETY: the comparison reads only the initialized register value.
        let active_pairs = { arch::_mm512_cmpneq_epi32_mask(packed, arch::_mm512_setzero_si512()) };
        if active_pairs != 0 {
            let first_pair = active_pairs.trailing_zeros() as usize * 2;
            let first_sample = start + first_pair + usize::from(row[start + first_pair] == 0);
            let last_pair = 15 - active_pairs.leading_zeros() as usize;
            let last_pair_start = start + last_pair * 2;
            let last_sample = last_pair_start + usize::from(row[last_pair_start + 1] != 0);
            left = left.min(first_sample / CHANNELS);
            right = right.max(last_sample / CHANNELS);
        }
    }
    for sample in vector_samples..row.len() {
        if row[sample] != 0 {
            let pixel = sample / CHANNELS;
            left = left.min(pixel);
            right = right.max(pixel);
        }
    }
    (left <= right).then_some((left, right))
}
