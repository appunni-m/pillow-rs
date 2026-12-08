//! AVX-512F dword-gather lookup shared by the exact L and P mode strategies.

#![allow(unsafe_code)]

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::error::PilError;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const LANES: usize = 16;

/// Applies the 256-entry inverse map with AVX-512F dword gathers.
///
/// # Safety
///
/// The caller must ensure the current CPU supports AVX-512F. The prepared
/// RemapPalette contract has already limited `dest_map` to 256 entries.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn execute(source: &[u8], dest_map: &[u8]) -> Result<Vec<u8>, PilError> {
    let mut lookup = [0i32; 256];
    for (new_index, &old_index) in dest_map.iter().enumerate() {
        lookup[usize::from(old_index)] = new_index as i32;
    }

    let mut output = try_filled_buffer(source.len(), 0u8)?;
    // SAFETY: dispatch selected this function only after AVX-512F host
    // capability validation. Every block is sixteen readable/writable bytes;
    // widened input indices are in 0..=255, inside the initialized lookup.
    unsafe { map_blocks(source, &mut output, &lookup) };
    if source.is_empty() {
        crate::compute::record_pipeline_operation_path("scalar-control");
    } else {
        crate::compute::record_pipeline_operation_vector_blocks(source.len().div_ceil(LANES) as u64);
        crate::compute::record_pipeline_operation_scalar_tail(0);
        crate::compute::record_pipeline_operation_path("avx512f-byte-gather");
    }
    Ok(output)
}

/// Maps sixteen-byte blocks and masks the final partial block through scratch.
///
/// # Safety
///
/// The caller must ensure the current CPU supports AVX-512F.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn map_blocks(source: &[u8], output: &mut [u8], lookup: &[i32; 256]) {
    for offset in (0..source.len()).step_by(LANES) {
        let valid_len = (source.len() - offset).min(LANES);
        let mut padded_input = [0u8; LANES];
        let input_pointer = if valid_len == LANES {
            source[offset..].as_ptr()
        } else {
            padded_input[..valid_len].copy_from_slice(&source[offset..offset + valid_len]);
            padded_input.as_ptr()
        };
        // SAFETY: each full block is readable, partial input is zero-padded,
        // widened indices are in 0..=255, and every gather addresses the
        // initialized i32 lookup. The output buffer is separate and exact-sized.
        unsafe {
            let input = arch::_mm_loadu_si128(input_pointer.cast());
            let indices = arch::_mm512_cvtepu8_epi32(input);
            let mapped = arch::_mm512_i32gather_epi32(indices, lookup.as_ptr(), 4);
            let packed = arch::_mm512_cvtepi32_epi8(mapped);
            if valid_len == LANES {
                arch::_mm_storeu_si128(output.as_mut_ptr().add(offset).cast(), packed);
            } else {
                let mut padded_output = [0u8; LANES];
                arch::_mm_storeu_si128(padded_output.as_mut_ptr().cast(), packed);
                output[offset..offset + valid_len].copy_from_slice(&padded_output[..valid_len]);
            }
        }
    }
}
