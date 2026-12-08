//! Shared AVX-512F table arithmetic for RGB-to-YCbCr conversion.

#![allow(
    unsafe_code,
    reason = "intrinsics are called from guarded AVX-512F leaves"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use super::native_rgb::YcbcrTables;

/// Applies Pillow's fixed-point RGB-to-YCbCr tables to sixteen dword lanes.
///
/// # Safety
/// AVX-512F must be available. Each channel lane must be in `0..=255`, and
/// every table must contain all 256 byte-indexed entries.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn convert_lanes(
    red: arch::__m512i,
    green: arch::__m512i,
    blue: arch::__m512i,
    tables: YcbcrTables,
) -> (arch::__m512i, arch::__m512i, arch::__m512i) {
    let (y_r, y_g, y_b, cb_r, cb_g, cb_b, cr_g, cr_b) = tables;
    // SAFETY: caller supplies byte-valued channel lanes and all fixed tables.
    unsafe {
        let y = clamp_byte(sum_three(
            gather_table(red, y_r.as_ptr()),
            gather_table(green, y_g.as_ptr()),
            gather_table(blue, y_b.as_ptr()),
        ));
        let chroma_bias = arch::_mm512_set1_epi32(128);
        let cb = clamp_byte(arch::_mm512_add_epi32(
            sum_three(
                gather_table(red, cb_r.as_ptr()),
                gather_table(green, cb_g.as_ptr()),
                gather_table(blue, cb_b.as_ptr()),
            ),
            chroma_bias,
        ));
        let cr = clamp_byte(arch::_mm512_add_epi32(
            sum_three(
                gather_table(red, cb_b.as_ptr()),
                gather_table(green, cr_g.as_ptr()),
                gather_table(blue, cr_b.as_ptr()),
            ),
            chroma_bias,
        ));
        (y, cb, cr)
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn gather_table(indices: arch::__m512i, table: *const i32) -> arch::__m512i {
    // SAFETY: the caller guarantees byte-valued indexes and a complete table.
    unsafe { arch::_mm512_i32gather_epi32(indices, table, 4) }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn sum_three(
    first: arch::__m512i,
    second: arch::__m512i,
    third: arch::__m512i,
) -> arch::__m512i {
    // SAFETY: callers enter this helper only from the guarded AVX-512F leaf.
    unsafe {
        let sum = arch::_mm512_add_epi32(arch::_mm512_add_epi32(first, second), third);
        arch::_mm512_srai_epi32(sum, 6)
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn clamp_byte(value: arch::__m512i) -> arch::__m512i {
    // SAFETY: callers enter this helper only from the guarded AVX-512F leaf.
    unsafe {
        let zero = arch::_mm512_setzero_si512();
        let maximum = arch::_mm512_set1_epi32(255);
        arch::_mm512_min_epi32(arch::_mm512_max_epi32(value, zero), maximum)
    }
}
