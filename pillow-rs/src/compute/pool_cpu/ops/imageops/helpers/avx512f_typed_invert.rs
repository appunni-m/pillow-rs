//! AVX-512F complements for exact typed high-depth Invert strategies.
// TODO(pillow-rs#3ptb): verify each declared high-depth mode's output, faults,
// selected/fallback receipts, and latency on the frozen CPU matrix.

#![allow(unsafe_code)] // Safe entries validate the admitted AVX-512F selection.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::sample::copy::try_copy_samples;
use crate::compute::registry::support::{Backend, OperationId, StrategyGuard, StrategySelection};
use crate::error::PilError;
use crate::raster::{ImageBuffer, Mode, Pixel};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const VECTOR_BYTES: usize = 64;
const F32_LANES: usize = VECTOR_BYTES / 4;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn invert_u16<P: Pixel<Subpixel = u16>>(
    image: &ImageBuffer<P, Vec<u16>>,
    mode: Mode,
    bytes_per_pixel: u8,
    selection: &StrategySelection,
) -> Result<ImageBuffer<P, Vec<u16>>, PilError> {
    validate(image, mode, bytes_per_pixel, 2, selection)?;
    crate::compute::pool_cpu::helpers::sample::avx512f_invert::invert_u16(image, selection)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn invert_f32<P: Pixel<Subpixel = f32>>(
    image: &ImageBuffer<P, Vec<f32>>,
    mode: Mode,
    bytes_per_pixel: u8,
    selection: &StrategySelection,
) -> Result<ImageBuffer<P, Vec<f32>>, PilError> {
    let samples = validate(image, mode, bytes_per_pixel, 4, selection)?;
    if !selection.selects_available_architecture(crate::compute::Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "AVX-512F typed Invert strategy is unavailable on this CPU".into(),
        ));
    }
    let vector_samples = samples / F32_LANES * F32_LANES;
    let mut output = try_copy_samples(image.as_raw())?;
    // SAFETY: the selection carries the captured AVX-512F capability proof;
    // validation checks the exact mode/layout and the loop uses full blocks.
    unsafe { invert_f32_blocks(image.as_raw(), &mut output, vector_samples) };
    for (destination, &sample) in output[vector_samples..samples]
        .iter_mut()
        .zip(&image.as_raw()[vector_samples..samples])
    {
        *destination = 1.0 - sample;
    }
    record_execution(vector_samples / F32_LANES, samples - vector_samples);
    ImageBuffer::from_raw(image.width(), image.height(), output)
        .ok_or_else(|| PilError::InternalError("AVX-512F f32 Invert output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn validate<P, T>(
    image: &ImageBuffer<P, Vec<T>>,
    mode: Mode,
    bytes_per_pixel: u8,
    sample_bytes: u8,
    selection: &StrategySelection,
) -> Result<usize, PilError>
where
    P: Pixel<Subpixel = T>,
    T: Copy,
{
    let dimensions = CheckedDims::new_allow_empty(image.width(), image.height(), bytes_per_pixel)?;
    let expected = dimensions.total_bytes();
    let actual = std::mem::size_of_val(image.as_raw().as_slice());
    if sample_bytes == 0
        || bytes_per_pixel % sample_bytes != 0
        || usize::from(sample_bytes) != std::mem::size_of::<T>()
        || expected < VECTOR_BYTES
        || expected != actual
        || expected % usize::from(sample_bytes) != 0
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != crate::compute::Architecture::Avx512F
        || selection.implementation.operation != OperationId::Invert
        || selection.implementation.mode != mode
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != crate::compute::Architecture::Avx512F
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::NativeTypedAvx512Invert {
                bytes_per_pixel,
                sample_bytes,
            })
    {
        return Err(PilError::InternalError(
            "typed Invert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(expected / usize::from(sample_bytes))
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn record_execution(vector_blocks: usize, scalar_samples: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_samples as u64);
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn invert_f32_blocks(source: &[f32], output: &mut [f32], samples: usize) {
    let one = arch::_mm512_set1_ps(1.0);
    for offset in (0..samples).step_by(F32_LANES) {
        // SAFETY: each iteration addresses one complete 64-byte sample block.
        unsafe {
            let values = arch::_mm512_loadu_ps(source.as_ptr().add(offset));
            arch::_mm512_storeu_ps(
                output.as_mut_ptr().add(offset),
                arch::_mm512_sub_ps(one, values),
            );
        }
    }
}
