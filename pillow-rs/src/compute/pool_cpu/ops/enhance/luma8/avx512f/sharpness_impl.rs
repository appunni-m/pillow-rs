//! AVX-512F Sharpness implementation for exact mode ImageLuma8.

use crate::error::PilError;
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness_avx512f::execute(
        source, factor, selection,
    )
}
