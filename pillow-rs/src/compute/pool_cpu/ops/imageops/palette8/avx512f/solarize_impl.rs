//! AVX-512F Solarize strategy for native palette indices.

// NO_PILLOW_SUPPORT: Pillow transforms P palette entries; this Rust route transforms indices.

use crate::compute::pool_cpu::ops::imageops::helpers::native_bytes::avx512f;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-16; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &GrayImage,
    threshold: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let bytes = avx512f::solarize(input.as_raw(), threshold, selection)?;
    let output = GrayImage::from_raw(input.width(), input.height(), bytes)
        .ok_or_else(|| PilError::InternalError("solarize P buffer mismatch".into()))?;
    Ok(DynamicImage::ImagePalette8(output))
}
