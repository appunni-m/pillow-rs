//! Shared AVX-512F kernel for dimension-only EffectNoise across source modes.

#![allow(unsafe_code)] // The selected AVX-512F strategy owns these instructions.

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::Architecture;
use crate::compute::pool_cpu::ops::effects::helpers::noise_vector::Kernel;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::pool_cpu::ops::effects::helpers::noise_vector::{clamp_sample, fill_deviates};
use crate::compute::registry::support::StrategySelection;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::registry::support::{Backend, OperationId, StrategyGuard};
use crate::error::PilError;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::helpers::effects::with_process_rng;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::raster::GrayImage;
use crate::raster::Mode;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn execute(
    kernel: Kernel,
    selection: StrategySelection,
    expected_mode: Mode,
) -> Result<GrayImage, PilError> {
    validate_selection(&selection, expected_mode)?;
    let pixels = usize::try_from(kernel.width)
        .ok()
        .and_then(|width| {
            usize::try_from(kernel.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::ValueError("AVX-512F EffectNoise pixel count overflow".into()))?;
    let sigma = f64::from(kernel.sigma as f32);
    let mut output = try_filled_buffer(pixels, 0u8)?;

    with_process_rng(|rng| {
        let mut pixel = 0usize;
        while pixel < pixels {
            let active = (pixels - pixel).min(8);
            let mut deviates = [0.0; 8];
            fill_deviates(rng, &mut deviates, active);
            // SAFETY: selection admits this implementation only when the host
            // supports AVX-512F; the fixed local array contains eight lanes.
            let values = unsafe { map_deviates(&deviates, sigma) };
            for (destination, value) in output[pixel..pixel + active]
                .iter_mut()
                .zip(values.into_iter().take(active))
            {
                *destination = clamp_sample(value);
            }
            pixel += active;
        }
    })?;

    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(pixels.div_ceil(8) as u64);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    GrayImage::from_raw(kernel.width, kernel.height, output)
        .ok_or_else(|| PilError::InternalError("AVX-512F EffectNoise shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn validate_selection(selection: &StrategySelection, expected_mode: Mode) -> Result<(), PilError> {
    let implementation = selection.implementation;
    if selection.requested_backend == Backend::Cpu
        && selection.requested_architecture == Architecture::Avx512F
        && implementation.backend == Backend::Cpu
        && implementation.operation == OperationId::EffectNoise
        && implementation.mode == expected_mode
        && implementation.architecture == Architecture::Avx512F
        && selection.guard == StrategyGuard::EffectNoiseVector
        && selection.selects_available_architecture(Architecture::Avx512F)
    {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "EffectNoise received an ineligible AVX-512F strategy selection".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub(crate) fn execute(
    _kernel: Kernel,
    _selection: StrategySelection,
    _expected_mode: Mode,
) -> Result<crate::raster::GrayImage, PilError> {
    Err(PilError::InternalError(
        "AVX-512F EffectNoise strategy is unavailable on this architecture".into(),
    ))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
unsafe fn map_deviates(deviates: &[f64; 8], sigma: f64) -> [f64; 8] {
    let mut output = [0.0; 8];
    // SAFETY: both pointers refer to initialized eight-element local arrays.
    unsafe {
        let source = arch::_mm512_loadu_pd(deviates.as_ptr());
        let scaled = arch::_mm512_mul_pd(source, arch::_mm512_set1_pd(sigma));
        let shifted = arch::_mm512_add_pd(scaled, arch::_mm512_set1_pd(128.0));
        arch::_mm512_storeu_pd(output.as_mut_ptr(), shifted);
    }
    output
}
