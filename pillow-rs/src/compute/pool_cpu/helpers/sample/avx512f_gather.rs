//! AVX-512F gathers of exact four-byte samples.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Gathers four neighborhoods from exact four-byte source samples.
///
/// # Safety
/// AVX-512F must be available. For every set bit in `masks[corner]`, the
/// corresponding index must be nonnegative and `source` must contain the full
/// four-byte range addressed by that pixel index. Unmasked lanes are not read.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn gather_four(
    source: &[u8],
    indices: &[[i32; 16]; 4],
    masks: [u16; 4],
) -> [[i32; 16]; 4] {
    let mut values = [[0_i32; 16]; 4];
    let base = source.as_ptr().cast::<i32>();
    // SAFETY: the caller validates host support and each active index addresses
    // four bytes inside `source`; scale 4 converts pixel indexes to byte offsets.
    // Inactive lanes are masked off.
    unsafe {
        let zero = arch::_mm512_setzero_si512();
        for corner in 0..4 {
            let offsets = arch::_mm512_loadu_si512(indices[corner].as_ptr().cast());
            let gathered = arch::_mm512_mask_i32gather_epi32(zero, masks[corner], offsets, base, 4);
            arch::_mm512_storeu_si512(values[corner].as_mut_ptr().cast(), gathered);
        }
    }
    values
}

/// Gathers one exact four-byte sample from each of sixteen active lanes.
///
/// # Safety
/// AVX-512F must be available. For every set bit in `mask`, the corresponding
/// index must be nonnegative and `source` must contain the full four-byte range
/// addressed by that pixel index. Unmasked lanes are not read.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn gather_one(source: &[u8], indices: &[i32; 16], mask: u16) -> [i32; 16] {
    let mut values = [0_i32; 16];
    let base = source.as_ptr().cast::<i32>();
    // SAFETY: the caller validates host support and each active index addresses
    // four bytes inside `source`; scale 4 converts pixel indexes to byte offsets.
    // Inactive lanes are masked off.
    unsafe {
        let offsets = arch::_mm512_loadu_si512(indices.as_ptr().cast());
        let gathered =
            arch::_mm512_mask_i32gather_epi32(arch::_mm512_setzero_si512(), mask, offsets, base, 4);
        arch::_mm512_storeu_si512(values.as_mut_ptr().cast(), gathered);
    }
    values
}
