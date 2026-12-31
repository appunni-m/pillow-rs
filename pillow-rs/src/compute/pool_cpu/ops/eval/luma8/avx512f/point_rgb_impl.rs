//! AVX-512F gather and compact-store strategy for L-to-RGB Point.

use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::helpers::bytes::lut_rgb_avx512f;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::{GrayImage, Mode, RgbImage};

const LUT_BYTES: usize = 256 * 3;
const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &GrayImage,
    lut: &[u8],
    selection: &StrategySelection,
    context: &ExecutionContext,
) -> Result<RgbImage, PilError> {
    let source = input.as_raw();
    let expected_output_len = source.len().checked_mul(3).ok_or_else(output_size_error)?;
    if lut.len() != LUT_BYTES {
        return Err(invalid_lut_error());
    }
    validate_selection(selection, context, source.len())?;

    let output = lut_rgb_avx512f::apply(source, lut, selection)?;
    if output.len() != expected_output_len {
        return Err(PilError::InternalError(
            "Point L-to-RGB AVX-512F output length mismatch".into(),
        ));
    }
    let image = RgbImage::from_raw(input.width(), input.height(), output)
        .ok_or_else(|| PilError::InternalError("Point L-to-RGB dimensions were invalid".into()))?;
    crate::compute::record_pipeline_operation_path("avx512f-point-l-to-rgb");
    crate::compute::record_pipeline_operation_vector_blocks(
        (source.len() / PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((source.len() % PIXELS_PER_BLOCK) as u64);
    Ok(image)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn output_size_error() -> PilError {
    PilError::InternalError("Point L-to-RGB output size overflowed".into())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn invalid_lut_error() -> PilError {
    PilError::InternalError("Point L-to-RGB kernel received an invalid LUT".into())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_selection(
    selection: &StrategySelection,
    context: &ExecutionContext,
    pixels: usize,
) -> Result<(), PilError> {
    let implementation = selection.implementation;
    let expected_guard = StrategyGuard::NativePointwiseBytesAtLeast {
        channels: 1,
        minimum_bytes: super::super::ops::POINT_RGB_MINIMUM_AVX512F_PIXELS,
    };
    if context.backend() != Backend::Cpu
        || context.architecture() != Architecture::Avx512F
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !context.permits_architecture(Architecture::Avx512F)
        || !context.supports_architecture(Architecture::Avx512F)
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::PointModeOutput
        || implementation.mode != Mode::ImageLuma8
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != expected_guard
        || pixels < super::super::ops::POINT_RGB_MINIMUM_AVX512F_PIXELS
    {
        return Err(PilError::InternalError(
            "Point L-to-RGB AVX-512F received an ineligible strategy selection".into(),
        ));
    }
    Ok(())
}
