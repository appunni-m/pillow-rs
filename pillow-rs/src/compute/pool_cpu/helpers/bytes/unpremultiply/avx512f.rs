//! AVX-512F exact byte unpremultiplication shared by mode-specific kernels.

#![allow(unsafe_code)] // Callers check AVX-512F selection before entering this leaf.

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// Pillow computes floor(value * 255 / alpha), retaining raw samples at the
// zero and full-alpha boundaries. The reciprocal estimate is corrected below.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn alpha_reciprocals() -> [i32; 256] {
    let mut reciprocals = [0; 256];
    let mut alpha = 1usize;
    while alpha < reciprocals.len() {
        reciprocals[alpha] = (65_536 / alpha) as i32;
        alpha += 1;
    }
    reciprocals
}

pub(crate) static ALPHA_RECIPROCALS: [i32; 256] = alpha_reciprocals();

/// Applies Pillow's exact floor unpremultiplication to sixteen byte lanes.
///
/// # Safety
/// AVX-512F must be available; vector values and alpha contain sixteen
/// nonnegative byte values widened to dwords, and reciprocals must match alpha.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn unpremultiply_byte_lanes(
    value: arch::__m512i,
    alpha: arch::__m512i,
    reciprocal: arch::__m512i,
) -> arch::__m512i {
    // SAFETY: this function is entered only by a caller with AVX-512F selected.
    {
        let numerator = arch::_mm512_mullo_epi32(value, arch::_mm512_set1_epi32(255));
        let estimate = arch::_mm512_srli_epi32(arch::_mm512_mullo_epi32(numerator, reciprocal), 16);
        let next = arch::_mm512_mullo_epi32(
            arch::_mm512_add_epi32(estimate, arch::_mm512_set1_epi32(1)),
            alpha,
        );
        let too_large = arch::_mm512_cmpgt_epi32_mask(next, numerator);
        let zero_alpha = arch::_mm512_cmpeq_epi32_mask(alpha, arch::_mm512_setzero_si512());
        let correction = !too_large & !zero_alpha;
        let corrected =
            arch::_mm512_add_epi32(estimate, arch::_mm512_maskz_set1_epi32(correction, 1));
        let bounded = arch::_mm512_min_epu32(corrected, arch::_mm512_set1_epi32(255));
        let full_alpha = arch::_mm512_cmpeq_epi32_mask(alpha, arch::_mm512_set1_epi32(255));
        arch::_mm512_mask_blend_epi32(full_alpha | zero_alpha, bounded, value)
    }
}
