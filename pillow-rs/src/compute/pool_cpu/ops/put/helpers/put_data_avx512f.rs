//! AVX-512F native byte-prefix copies for exact PutData mode strategies.

// TODO(pillow-rs#3ptb): run the generated empty/below/at/above-64-byte cases
// for all 16 modes under AVX-512F, Sse2, and Default profiles; verify
// selected/fallback receipts and compare full-call latency before retaining
// the AVX-512F rows.
#![allow(unsafe_code)] // The retained architecture selection proves AVX-512F availability.

use crate::checked_dims::CheckedDims;
use crate::compute::Architecture;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::put::helpers::put_data::DataInput;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

#[cfg(target_arch = "x86")]
use std::arch::x86 as x86_arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as x86_arch;

const VECTOR_BYTES: usize = 64;

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute<P: Pixel<Subpixel = u8>>(
    input: DataInput<'_, P>,
    selection: &StrategySelection,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError> {
    if !selection.selects_available_architecture(Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "PutData AVX-512F strategy is unavailable on this CPU".into(),
        ));
    }
    let dimensions =
        CheckedDims::new_allow_empty(input.image.width(), input.image.height(), P::CHANNEL_COUNT)?;
    let native_len = dimensions.total_bytes();
    let source = input.image.as_raw().get(..native_len).ok_or_else(|| {
        PilError::InternalError("PutData AVX-512F source storage is too short".into())
    })?;
    if native_len == 0 || input.data.len() < VECTOR_BYTES || input.data.len() >= native_len {
        return Err(PilError::InternalError(
            "PutData AVX-512F strategy received an ineligible byte prefix".into(),
        ));
    }

    let full_bytes = input.data.len() / VECTOR_BYTES * VECTOR_BYTES;
    let mut output = try_buffer_with_capacity(native_len)?;
    output.extend_from_slice(source);
    // SAFETY: the selection retains AVX-512F admission, and full_bytes is a
    // multiple of 64 bounded by both the payload and output prefix.
    unsafe { copy_full_blocks(input.data, &mut output, full_bytes) };
    output[full_bytes..input.data.len()].copy_from_slice(&input.data[full_bytes..]);
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks((full_bytes / VECTOR_BYTES) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((input.data.len() - full_bytes) as u64);
    crate::image_utils::typed_bytes_to_buffer(dimensions, output)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn copy_full_blocks(source: &[u8], output: &mut [u8], full_bytes: usize) {
    use x86_arch::{_mm512_loadu_si512, _mm512_storeu_si512};

    // SAFETY: the caller establishes a complete, equal-sized 64-byte block span.
    unsafe {
        for offset in (0..full_bytes).step_by(VECTOR_BYTES) {
            let block = _mm512_loadu_si512(source.as_ptr().add(offset).cast());
            _mm512_storeu_si512(output.as_mut_ptr().add(offset).cast(), block);
        }
    }
}
