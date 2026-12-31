//! AVX-512F gather and compact-store strategy for native L Colorize.

use crate::compute::pool_cpu::helpers::bytes::lut_rgb_avx512f;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    gray: &[u8],
    width: u32,
    height: u32,
    lut: &[[u8; 256]; 3],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let bytes = lut_rgb_avx512f::apply(gray, lut.as_flattened(), selection)?;
    let output = RgbImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("Colorize RGB buffer mismatch".into()))?;
    crate::compute::record_pipeline_operation_path("avx512f-colorize-l-to-rgb");
    crate::compute::record_pipeline_operation_vector_blocks((gray.len() / PIXELS_PER_BLOCK) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((gray.len() % PIXELS_PER_BLOCK) as u64);
    Ok(DynamicImage::ImageRgb8(output))
}
