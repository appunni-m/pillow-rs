//! Shared AVX-512F arithmetic for packed three-byte RGB source pixels.

#![allow(
    unsafe_code,
    reason = "intrinsics are called from guarded AVX-512F leaves"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::compute::pool_cpu::ops::color::helpers::convert::rgb_luma_avx512f::rounded_luma_lanes;

const ACTIVE_LANES: u16 = 0x7fff;

/// Calculates Pillow's rounded L24 value for the first fifteen pixels.
///
/// # Safety
/// AVX-512F must be available and `source` must point to a readable 48-byte
/// RGB24 block. Gather lane fifteen is masked for scalar handling.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn rounded_luma(source: *const u8) -> arch::__m512i {
    // SAFETY: caller guarantees one complete RGB24 block; the mask disables
    // the gather at byte offset 45 and active gathers end at byte offset 45.
    unsafe {
        // `setr` preserves argument order from lane 0; ascending offsets keep
        // active gather lanes aligned with RGB pixels 0 through 14.
        let offsets =
            arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
        let packed = arch::_mm512_mask_i32gather_epi32(
            arch::_mm512_setzero_si512(),
            ACTIVE_LANES,
            offsets,
            source.cast(),
            1,
        );
        let byte_mask = arch::_mm512_set1_epi32(0xff);
        let red = arch::_mm512_and_si512(packed, byte_mask);
        let green = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
        let blue = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
        rounded_luma_lanes(red, green, blue)
    }
}
