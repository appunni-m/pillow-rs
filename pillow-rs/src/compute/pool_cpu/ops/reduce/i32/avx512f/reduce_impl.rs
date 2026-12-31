//! AVX-512F 2x2 reduction for exact signed ImageI32 samples.

#![allow(unsafe_code)] // This leaf validates its retained context and strategy before the kernel.

use crate::checked_dims::CheckedDims;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

const LANES: usize = super::super::super::helpers::i32_avx512f::LANES;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    context: &ExecutionContext,
    selection: &StrategySelection,
    input: &RgbaImage,
    x_factor: u32,
    y_factor: u32,
) -> Result<DynamicImage, PilError> {
    validate_strategy(context, selection, input)?;
    let output_width = input.width().div_ceil(x_factor.max(1));
    let output_height = input.height().div_ceil(y_factor.max(1));
    if x_factor != 2
        || y_factor != 2
        || !input.width().is_multiple_of(2)
        || !input.height().is_multiple_of(2)
        || !(output_width as usize).is_multiple_of(LANES)
    {
        return super::super::super::helpers::scalar32::reduce_i32(input, x_factor, y_factor)
            .map(DynamicImage::ImageI32);
    }

    let source_width = usize::try_from(input.width())
        .map_err(|_| PilError::InternalError("ImageI32 AVX-512F width overflow".into()))?;
    let mut output = CheckedDims::new(output_width, output_height, 4)?.try_alloc_buffer()?;
    let source = input.as_raw();
    for output_y in 0..output_height as usize {
        let top = output_y * 2 * source_width * 4;
        let bottom = top + source_width * 4;
        for output_x in (0..output_width as usize).step_by(LANES) {
            let source_x = output_x * 8;
            // SAFETY: validate_strategy confirms the injected AVX-512F context and selected guard;
            // the shape checks above ensure each row pointer spans 32 valid i32 samples.
            let values = unsafe {
                super::super::super::helpers::i32_avx512f::reduce_quartet_block(
                    source.as_ptr().add(top + source_x).cast(),
                    source.as_ptr().add(bottom + source_x).cast(),
                )
            };
            let destination = (output_y * output_width as usize + output_x) * 4;
            for (lane, value) in values.into_iter().enumerate() {
                let offset = destination + lane * 4;
                output[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    RgbaImage::from_raw(output_width, output_height, output)
        .map(DynamicImage::ImageI32)
        .ok_or_else(|| PilError::InternalError("failed to construct I Reduce output".into()))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_strategy(
    context: &ExecutionContext,
    selection: &StrategySelection,
    input: &RgbaImage,
) -> Result<(), PilError> {
    let dimensions = CheckedDims::new(input.width(), input.height(), 4)?;
    let implementation = selection.implementation;
    if context.backend() != Backend::Cpu
        || context.architecture() != Architecture::Avx512F
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !context.permits_architecture(Architecture::Avx512F)
        || !context.supports_architecture(Architecture::Avx512F)
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::Reduce
        || implementation.mode != Mode::ImageI32
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != (StrategyGuard::ReduceI32Vector { lanes: 16 })
        || input.as_raw().len() != dimensions.total_bytes()
    {
        return Err(PilError::InternalError(
            "ImageI32 AVX-512F Reduce received an ineligible strategy request".into(),
        ));
    }
    Ok(())
}
