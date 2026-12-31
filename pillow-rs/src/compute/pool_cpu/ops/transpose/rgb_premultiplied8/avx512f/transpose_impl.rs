//! Exact RGBa adapter for the shared AVX-512F pixel permutation.

use crate::error::PilError;
use crate::pipeline::TransposeMethod;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &super::super::Input,
    method: &TransposeMethod,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let (width, height, raw) =
        crate::compute::pool_cpu::ops::transpose::helpers::avx512f::transpose_native32(
            image.as_raw(),
            image.width(),
            image.height(),
            *method,
            selection,
        )?;
    let output = super::super::Input::from_raw(width, height, raw)
        .ok_or_else(|| PilError::InternalError("RGBa AVX-512F transpose shape mismatch".into()))?;
    Ok(DynamicImage::ImageRgbPremultiplied8(output))
}
