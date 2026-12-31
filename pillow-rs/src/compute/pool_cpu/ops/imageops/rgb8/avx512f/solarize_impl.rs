//! AVX-512F Solarize strategy for native RGB samples.

use crate::compute::pool_cpu::ops::imageops::helpers::native_bytes::avx512f;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-16; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &RgbImage,
    threshold: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let bytes = avx512f::solarize(input.as_raw(), threshold, selection)?;
    let output = RgbImage::from_raw(input.width(), input.height(), bytes)
        .ok_or_else(|| PilError::InternalError("solarize RGB buffer mismatch".into()))?;
    Ok(DynamicImage::ImageRgb8(output))
}
