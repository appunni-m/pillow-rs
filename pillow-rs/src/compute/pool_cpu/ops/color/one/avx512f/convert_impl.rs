//! AVX-512F expansion of bilevel samples into native I;16 carriers.

#![allow(unsafe_code)] // Exact strategy and host checks guard the AVX-512F leaf.

use crate::checked_dims::CheckedDims;
use crate::compute::Architecture;
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::registry::support::{Backend, OperationId, StrategyGuard, StrategySelection};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_target(target)?;
    validate_selection(target, &selection)?;
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    if source.as_raw().len() != dims.total_pixels() {
        return Err(PilError::InternalError(
            "One Convert source storage did not match its dimensions".into(),
        ));
    }

    let pixels = dims.total_pixels();
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let mut samples = try_filled_buffer(pixels, 0u16)?;
    if vector_pixels != 0 {
        // SAFETY: selection validation checked host AVX-512F support; source
        // and output lengths match `pixels`, are disjoint, and the vector span
        // covers complete sixteen-pixel blocks.
        unsafe { expand_blocks(source.as_raw(), &mut samples, vector_pixels) };
    }
    for (sample, &source_sample) in samples[vector_pixels..]
        .iter_mut()
        .zip(&source.as_raw()[vector_pixels..])
    {
        *sample = if source_sample == 0 {
            0
        } else {
            u16::from(u8::MAX)
        };
    }

    crate::compute::record_pipeline_operation_vector_blocks(
        u64::try_from(vector_pixels / PIXELS_PER_BLOCK).unwrap_or(u64::MAX),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        u64::try_from(pixels - vector_pixels).unwrap_or(u64::MAX),
    );
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_allocation(
        samples
            .capacity()
            .saturating_mul(std::mem::size_of::<u16>()),
    );
    super::super::helpers::i16::finish(source.width(), source.height(), target, samples)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn validate_target(target: Mode) -> Result<(), PilError> {
    if super::super::ops::is_luma16_target(target) {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "One Convert selected an undeclared I;16 target".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::One
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard != StrategyGuard::ConvertTargetModeNonEmpty(target)
        || !selection.selects_available_architecture(Architecture::Avx512F)
    {
        return Err(PilError::InternalError(
            "One Convert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Expands sixteen source samples into sixteen u16 results.
///
/// # Safety
/// AVX-512F must be available. `source` and `output` must each contain at least
/// `vector_pixels` initialized entries, and `vector_pixels` must be a multiple
/// of sixteen. Their active spans must not overlap.
#[target_feature(enable = "avx512f")]
unsafe fn expand_blocks(source: &[u8], output: &mut [u16], vector_pixels: usize) {
    for offset in (0..vector_pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: this target-feature leaf is reached only after the caller's
        // AVX-512F check, and every iteration stays within complete blocks.
        unsafe {
            let packed = arch::_mm_loadu_si128(source.as_ptr().add(offset).cast());
            let expanded = arch::_mm512_cvtepu8_epi32(packed);
            let nonzero = arch::_mm512_cmpgt_epi32_mask(expanded, arch::_mm512_setzero_si512());
            let binary = arch::_mm512_maskz_mov_epi32(nonzero, arch::_mm512_set1_epi32(255));
            let narrowed = arch::_mm512_cvtepi32_epi16(binary);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(offset).cast(), narrowed);
        }
    }
}
