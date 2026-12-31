use crate::compute::helpers::enhance::ContrastBase;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    base: &ContrastBase,
    factor: f64,
    selection: &StrategySelection,
) -> Result<GrayImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::contrast::execute_avx512f::<_, 1>(
        source, base, factor, selection,
    )
}
