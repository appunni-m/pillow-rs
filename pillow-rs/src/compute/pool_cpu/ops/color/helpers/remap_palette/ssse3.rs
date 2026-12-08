//! SSSE3 byte lookup shared by the exact L and P mode strategies.

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::error::PilError;

/// Applies the 256-entry inverse map with native SSSE3 byte shuffles.
///
/// # Safety
///
/// The caller must ensure the current CPU supports SSSE3.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
#[target_feature(enable = "ssse3")]
#[allow(unsafe_code)]
pub(crate) unsafe fn execute(source: &[u8], dest_map: &[u8]) -> Result<Vec<u8>, PilError> {
    let inverse = super::super::inverse_map(dest_map);
    let tables: [[u8; 16]; 16] = std::array::from_fn(|table| {
        let start = table * 16;
        std::array::from_fn(|lane| inverse[start + lane])
    });
    let mut output = try_filled_buffer(source.len(), 0u8)?;

    #[cfg(target_arch = "x86")]
    use core::arch::x86::{
        _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_or_si128, _mm_set1_epi8,
        _mm_setzero_si128, _mm_shuffle_epi8, _mm_srli_epi16, _mm_storeu_si128,
    };
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::{
        _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_or_si128, _mm_set1_epi8,
        _mm_setzero_si128, _mm_shuffle_epi8, _mm_srli_epi16, _mm_storeu_si128,
    };

    // SAFETY: the function contract requires SSSE3. Full blocks load/store
    // sixteen bytes within the source/output slices. A partial input block is
    // copied into a zero-padded local array and its output is staged before
    // copying only the valid lanes. Each table contains sixteen initialized
    // bytes, and the output is a separate owned allocation.
    unsafe {
        let nibble_mask = _mm_set1_epi8(0x0f);
        for offset in (0..source.len()).step_by(16) {
            let valid_len = (source.len() - offset).min(16);
            let mut padded_input = [0u8; 16];
            let input_pointer = if valid_len == 16 {
                source.as_ptr().add(offset)
            } else {
                padded_input[..valid_len].copy_from_slice(&source[offset..offset + valid_len]);
                padded_input.as_ptr()
            };
            let input = _mm_loadu_si128(input_pointer.cast());
            let low = _mm_and_si128(input, nibble_mask);
            let high = _mm_and_si128(_mm_srli_epi16::<4>(input), nibble_mask);
            let mut mapped = _mm_setzero_si128();
            for (bucket, table) in tables.iter().enumerate() {
                let values = _mm_loadu_si128(table.as_ptr().cast());
                let gathered = _mm_shuffle_epi8(values, low);
                let selected = _mm_cmpeq_epi8(high, _mm_set1_epi8(bucket as i8));
                mapped = _mm_or_si128(mapped, _mm_and_si128(gathered, selected));
            }
            if valid_len == 16 {
                _mm_storeu_si128(output.as_mut_ptr().add(offset).cast(), mapped);
            } else {
                let mut padded_output = [0u8; 16];
                _mm_storeu_si128(padded_output.as_mut_ptr().cast(), mapped);
                output[offset..offset + valid_len].copy_from_slice(&padded_output[..valid_len]);
            }
        }
    }
    if source.is_empty() {
        crate::compute::record_pipeline_operation_path("scalar-control");
    } else {
        crate::compute::record_pipeline_operation_vector_blocks(source.len().div_ceil(16) as u64);
        crate::compute::record_pipeline_operation_scalar_tail(0);
        crate::compute::record_pipeline_operation_path("ssse3-byte-lut");
    }
    Ok(output)
}
