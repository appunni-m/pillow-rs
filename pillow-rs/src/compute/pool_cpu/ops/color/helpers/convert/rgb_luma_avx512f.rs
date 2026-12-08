//! Shared AVX-512F RGB lane arithmetic for Pillow's rounded L conversion.

#![allow(
    unsafe_code,
    reason = "intrinsics are called from guarded AVX-512F leaves"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Calculates Pillow's rounded L sample for sixteen RGB lanes.
///
/// # Safety
/// AVX-512F must be available. Every input lane must contain an integer in
/// `0..=255`; the weighted sum then fits in signed 32-bit arithmetic.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn rounded_luma_lanes(
    red: arch::__m512i,
    green: arch::__m512i,
    blue: arch::__m512i,
) -> arch::__m512i {
    // Keep the Default RGB8 coefficients and 32768 rounding bias.
    unsafe {
        let weighted = arch::_mm512_add_epi32(
            arch::_mm512_add_epi32(
                arch::_mm512_mullo_epi32(red, arch::_mm512_set1_epi32(19_595)),
                arch::_mm512_mullo_epi32(green, arch::_mm512_set1_epi32(38_470)),
            ),
            arch::_mm512_add_epi32(
                arch::_mm512_mullo_epi32(blue, arch::_mm512_set1_epi32(7_471)),
                arch::_mm512_set1_epi32(32_768),
            ),
        );
        arch::_mm512_srli_epi32::<16>(weighted)
    }
}
