//! Shared AVX-512F sample scaling for exact-mode high-depth Convert owners.

#![allow(unsafe_code)] // Mode owners validate the exact selected strategy before calling kernels.

use crate::compute::registry::support::{OperationId, StrategyGuard};
use crate::compute::{Architecture, Backend, registry::support::StrategySelection};
use crate::error::PilError;
use crate::raster::Mode;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

pub(crate) const SAMPLES_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn validate_convert_selection(
    selection: &StrategySelection,
    source_mode: Mode,
    target_mode: Mode,
    source_bytes_per_pixel: u8,
) -> Result<(), PilError> {
    let expected_guard = StrategyGuard::ConvertTargetPixelsAvx512F {
        target_mode,
        source_bytes_per_pixel,
        minimum_pixels: SAMPLES_PER_BLOCK,
    };
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != source_mode
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard != expected_guard
        || !selection.selects_available_architecture(Architecture::Avx512F)
    {
        return Err(PilError::InternalError(
            "Convert received an ineligible AVX-512F high-depth strategy".into(),
        ));
    }
    Ok(())
}

/// Normalizes complete groups of sixteen native u16 samples into f32 samples.
///
/// # Safety
/// AVX-512F must be available. Both slices must have equal lengths divisible
/// by sixteen and must refer to non-overlapping storage.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn normalize_u16_to_f32(source: &[u16], output: &mut [f32]) {
    // SAFETY: the caller establishes AVX-512F availability and exact block extents.
    unsafe { normalize_u16_blocks(source, output) };
}

/// Maps complete groups of sixteen f32 samples to the raster's normalized u16.
/// This matches `FromPrimitive<f32> for u16`: clamp to [0, 1], multiply by
/// 65535, and round ties away from zero; NaN maps to the upper bound.
///
/// # Safety
/// AVX-512F must be available. Both slices must have equal lengths divisible
/// by sixteen and must refer to non-overlapping storage.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn normalize_f32_to_u16(source: &[f32], output: &mut [u16]) {
    // SAFETY: the caller establishes AVX-512F availability and exact block extents.
    unsafe { normalize_f32_blocks(source, output) };
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Converts complete blocks of u16 samples into normalized f32 values.
/// # Safety
/// AVX-512F must be available; both slices must have equal lengths divisible
/// by sixteen and must refer to non-overlapping storage.
#[target_feature(enable = "avx512f")]
unsafe fn normalize_u16_blocks(source: &[u16], output: &mut [f32]) {
    let scale = arch::_mm512_set1_ps(u16::MAX as f32);
    for offset in (0..source.len()).step_by(SAMPLES_PER_BLOCK) {
        // SAFETY: the public leaf requires equal, sixteen-sample-aligned slices.
        unsafe {
            let packed = arch::_mm256_loadu_si256(source.as_ptr().add(offset).cast());
            let widened = arch::_mm512_cvtepu16_epi32(packed);
            let values = arch::_mm512_cvtepi32_ps(widened);
            // The u16 domain already lies in [0, 65535], so Default's clamp is a no-op.
            let normalized = arch::_mm512_div_ps(values, scale);
            arch::_mm512_storeu_ps(output.as_mut_ptr().add(offset), normalized);
        }
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Converts complete blocks of normalized f32 samples into u16 values.
/// # Safety
/// AVX-512F must be available; both slices must have equal lengths divisible
/// by sixteen and must refer to non-overlapping storage.
#[target_feature(enable = "avx512f")]
unsafe fn normalize_f32_blocks(source: &[f32], output: &mut [u16]) {
    let one = arch::_mm512_set1_ps(1.0);
    let zero = arch::_mm512_setzero_ps();
    let scale = arch::_mm512_set1_ps(u16::MAX as f32);
    let half = arch::_mm512_set1_ps(0.5);
    for offset in (0..source.len()).step_by(SAMPLES_PER_BLOCK) {
        // SAFETY: the public leaf requires equal, sixteen-sample-aligned slices.
        unsafe {
            let values = arch::_mm512_loadu_ps(source.as_ptr().add(offset));
            // Ordered comparison maps NaN and values >= 1 to one; the max
            // below clamps finite negative inputs to zero before scaling.
            let below_one = arch::_mm512_cmp_ps_mask(values, one, arch::_CMP_LT_OQ);
            let normalized = arch::_mm512_mask_blend_ps(below_one, one, values);
            let nonnegative = arch::_mm512_max_ps(normalized, zero);
            let scaled = arch::_mm512_mul_ps(nonnegative, scale);
            let truncated = arch::_mm512_cvttps_epi32(scaled);
            // Compare the exact fraction instead of adding 0.5, which can
            // round values just below a tie differently from f32::round.
            let fraction = arch::_mm512_sub_ps(scaled, arch::_mm512_cvtepi32_ps(truncated));
            let round_up = arch::_mm512_cmp_ps_mask(fraction, half, arch::_CMP_GE_OQ);
            let rounded =
                arch::_mm512_add_epi32(truncated, arch::_mm512_maskz_set1_epi32(round_up, 1));
            let packed = arch::_mm512_cvtepi32_epi16(rounded);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(offset).cast(), packed);
        }
    }
}
