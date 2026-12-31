//! AVX-512F bytewise native ImageOps kernels.
// TODO(pillow-rs#3ptb): verify L, P, and RGB Posterize/Solarize outputs,
// faults, selected/fallback receipts, and per-mode latency.

#![allow(unsafe_code)] // The safe entry checks the cached AVX-512F capability.

use crate::error::PilError;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn posterize(
    source: &[u8],
    bits: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Vec<u8>, PilError> {
    if !(1..=8).contains(&bits) {
        return Err(PilError::ValueError(
            "posterize bits must be in range 1..=8".into(),
        ));
    }
    let mask = !((1u8 << u32::from(8 - bits)) - 1);
    let vector_bytes = source.len() / 64 * 64;
    if vector_bytes > 0
        && !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(PilError::InternalError(
            "AVX-512F Posterize strategy is unavailable on this CPU".into(),
        ));
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(source.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.resize(source.len(), 0);
    for offset in (0..vector_bytes).step_by(64) {
        // SAFETY: the cached host capability confirms AVX-512F. Here `offset + 64
        // <= vector_bytes <= source.len()`, and `output` has the same length;
        // they are separate allocations, so the 64-byte read and write do not
        // alias. The unaligned intrinsics impose no alignment requirement.
        unsafe {
            posterize_block(
                source.as_ptr().add(offset),
                output.as_mut_ptr().add(offset),
                mask,
            );
        }
    }
    for (input, output) in source[vector_bytes..]
        .iter()
        .zip(&mut output[vector_bytes..])
    {
        *output = *input & mask;
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_bytes / 64) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((source.len() - vector_bytes) as u64);
    crate::compute::record_pipeline_operation_path("avx512f");
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn solarize(
    source: &[u8],
    threshold: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Vec<u8>, PilError> {
    let vector_bytes = source.len() / 64 * 64;
    if vector_bytes > 0
        && !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(PilError::InternalError(
            "AVX-512F Solarize strategy is unavailable on this CPU".into(),
        ));
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(source.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.resize(source.len(), 0);
    for offset in (0..vector_bytes).step_by(64) {
        // SAFETY: the cached host capability confirms AVX-512F. Both slices
        // contain the complete non-overlapping block at this offset.
        unsafe {
            solarize_block(
                source.as_ptr().add(offset),
                output.as_mut_ptr().add(offset),
                threshold,
            );
        }
    }
    for (&input, output) in source[vector_bytes..]
        .iter()
        .zip(&mut output[vector_bytes..])
    {
        *output = if input >= threshold {
            u8::MAX - input
        } else {
            input
        };
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_bytes / 64) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((source.len() - vector_bytes) as u64);
    crate::compute::record_pipeline_operation_path("avx512f");
    Ok(output)
}

/// # Safety
/// The caller must provide valid, non-overlapping 64-byte readable and
/// writable blocks and execute only when the current CPU supports AVX-512F.
// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn posterize_block(source: *const u8, output_ptr: *mut u8, mask: u8) {
    // SAFETY: the unsafe caller contract guarantees both complete blocks and
    // AVX-512F support for this target-feature function.
    unsafe {
        let input = arch::_mm512_loadu_si512(source.cast());
        let mask = arch::_mm512_set1_epi32(i32::from_ne_bytes([mask; 4]));
        let output = arch::_mm512_and_si512(input, mask);
        arch::_mm512_storeu_si512(output_ptr.cast(), output);
    }
}

/// # Safety
/// The caller provides complete, non-overlapping 64-byte blocks and AVX-512F.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn solarize_block(source: *const u8, output_ptr: *mut u8, threshold: u8) {
    // SAFETY: the caller guarantees valid 64-byte blocks and AVX-512F support.
    unsafe {
        let input = arch::_mm512_loadu_si512(source.cast());
        let high_mask = arch::_mm512_set1_epi32(i32::from_ne_bytes([0x80; 4]));
        let low_mask = arch::_mm512_set1_epi32(i32::from_ne_bytes([0x7f; 4]));
        let thresholds = arch::_mm512_set1_epi32(i32::from_ne_bytes([threshold; 4]));
        let input_high = arch::_mm512_and_si512(input, high_mask);
        let threshold_high = arch::_mm512_and_si512(thresholds, high_mask);
        // The high-bit bias keeps every byte subtraction nonnegative, so
        // dword subtraction cannot borrow across adjacent byte lanes.
        let input_low_biased =
            arch::_mm512_or_si512(arch::_mm512_and_si512(input, low_mask), high_mask);
        let threshold_low = arch::_mm512_and_si512(thresholds, low_mask);
        let low_greater_or_equal = arch::_mm512_and_si512(
            arch::_mm512_sub_epi32(input_low_biased, threshold_low),
            high_mask,
        );
        let equal_high_bits = arch::_mm512_xor_si512(
            high_mask,
            arch::_mm512_xor_si512(input_high, threshold_high),
        );
        let input_high_and_threshold_low = arch::_mm512_and_si512(
            input_high,
            arch::_mm512_xor_si512(threshold_high, high_mask),
        );
        let greater_or_equal_bits = arch::_mm512_or_si512(
            input_high_and_threshold_low,
            arch::_mm512_and_si512(equal_high_bits, low_greater_or_equal),
        );
        let lane_bits = arch::_mm512_srli_epi32::<7>(greater_or_equal_bits);
        let lane_mask = arch::_mm512_mullo_epi32(lane_bits, arch::_mm512_set1_epi32(255));
        let output = arch::_mm512_xor_si512(input, lane_mask);
        arch::_mm512_storeu_si512(output_ptr.cast(), output);
    }
}
