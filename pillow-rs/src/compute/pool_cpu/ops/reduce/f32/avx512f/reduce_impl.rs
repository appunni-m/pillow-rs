//! AVX-512F 2x2 reduction strategy for exact ImageF32 storage.

#![allow(unsafe_code)] // This leaf validates its retained context and strategy before the kernel.

use crate::compute::pool_cpu::ops::reduce::f32::helpers::storage;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;

const LANES: usize = 16;
const EVEN_INDICES: [i32; LANES] = [0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30];
const ODD_INDICES: [i32; LANES] = [1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29, 31];

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    context: &ExecutionContext,
    selection: &StrategySelection,
    input: &RgbaImage,
    x_factor: u32,
    y_factor: u32,
) -> Result<DynamicImage, PilError> {
    validate_strategy(context, selection)?;
    let output_width = input.width().div_ceil(x_factor.max(1));
    let output_height = input.height().div_ceil(y_factor.max(1));
    if x_factor != 2
        || y_factor != 2
        || !input.width().is_multiple_of(2)
        || !input.height().is_multiple_of(2)
        || !(output_width as usize).is_multiple_of(LANES)
    {
        return super::super::default::reduce_impl::execute(input, x_factor, y_factor);
    }

    let source = storage::source_samples(input)?;
    let source_width = usize::try_from(input.width())
        .map_err(|_| PilError::InternalError("ImageF32 AVX-512F width overflow".into()))?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(storage::output_capacity(output_width, output_height)?)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for output_y in 0..output_height as usize {
        let source_top = output_y * 2 * source_width;
        let source_bottom = source_top + source_width;
        for output_x in (0..output_width as usize).step_by(LANES) {
            let source_x = output_x * 2;
            // SAFETY: source_samples checked exact width*height storage. The even 2x2 shape and
            // 16-output-pixel block guards make each selected source span 32 initialized samples;
            // validate_strategy confirms AVX-512F support for the selected CPU strategy.
            let block = unsafe {
                reduce_row(
                    source.as_ptr().add(source_top + source_x),
                    source.as_ptr().add(source_bottom + source_x),
                )
            };
            storage::append_samples(&mut output, &block);
        }
    }
    storage::finish_output(output_width, output_height, output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_strategy(
    context: &ExecutionContext,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    let implementation = selection.implementation;
    if context.backend() != Backend::Cpu
        || context.architecture() != Architecture::Avx512F
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !context.permits_architecture(Architecture::Avx512F)
        || !context.supports_architecture(Architecture::Avx512F)
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::Reduce
        || implementation.mode != Mode::ImageF32
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != (StrategyGuard::ReduceF32Vector { lanes: 16 })
    {
        return Err(PilError::InternalError(
            "ImageF32 AVX-512F Reduce received an ineligible strategy request".into(),
        ));
    }
    Ok(())
}

/// # Safety
/// `top` and `bottom` must each point to 32 initialized `f32` samples, and the caller must
/// have established AVX-512F support.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn reduce_row(top: *const f32, bottom: *const f32) -> [f32; LANES] {
    // SAFETY: both row pointers address 32 source samples for this block.
    let even = unsafe { arch::_mm512_loadu_si512(EVEN_INDICES.as_ptr().cast()) };
    let odd = unsafe { arch::_mm512_loadu_si512(ODD_INDICES.as_ptr().cast()) };
    let top_first = unsafe { arch::_mm512_loadu_ps(top) };
    let top_second = unsafe { arch::_mm512_loadu_ps(top.add(LANES)) };
    let bottom_first = unsafe { arch::_mm512_loadu_ps(bottom) };
    let bottom_second = unsafe { arch::_mm512_loadu_ps(bottom.add(LANES)) };
    let top_left = arch::_mm512_permutex2var_ps(top_first, even, top_second);
    let top_right = arch::_mm512_permutex2var_ps(top_first, odd, top_second);
    let bottom_left = arch::_mm512_permutex2var_ps(bottom_first, even, bottom_second);
    let bottom_right = arch::_mm512_permutex2var_ps(bottom_first, odd, bottom_second);
    let sum = arch::_mm512_add_ps(
        arch::_mm512_add_ps(arch::_mm512_add_ps(top_left, top_right), bottom_left),
        bottom_right,
    );
    let mut quartets = [0.0; LANES];
    unsafe { arch::_mm512_storeu_ps(quartets.as_mut_ptr(), sum) };
    quartets.map(super::super::helpers::vector::average_quartet)
}
