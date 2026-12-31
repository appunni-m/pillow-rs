//! AVX2/FMA I-mode strategy for 5x5 convolution.

use super::super::helpers::{X86SeparateMulAdd, uniform_i32_filter5x5_is_identity_with_arithmetic};
use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbaImage,
    kernel: &[f32; 25],
    scale: f32,
    offset: f32,
) -> Result<DynamicImage, PilError> {
    let normalized = std::array::from_fn(|index| kernel[index] / scale);
    if uniform_i32_filter5x5_is_identity_with_arithmetic(
        source.as_raw(),
        source.width() as usize,
        source.height() as usize,
        &normalized,
        offset + 0.5,
        &X86SeparateMulAdd,
    ) {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(DynamicImage::ImageI32(source.try_clone_owned()?));
    }

    let mut output = try_copy_bytes(source.as_raw())?;
    super::filter5x5_kernel::native_filter_5x5_i32_rows(
        source.as_raw(),
        &mut output,
        source.width() as usize,
        source.height() as usize,
        &normalized,
        offset + 0.5,
    )
    .ok_or_else(|| PilError::ValueError("filter_5x5_i32: buffer error".into()))?;
    let output = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::ValueError("filter_5x5_i32: buffer error".into()))?;
    Ok(DynamicImage::ImageI32(output))
}
