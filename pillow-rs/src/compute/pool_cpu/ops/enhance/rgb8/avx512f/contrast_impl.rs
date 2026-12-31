use crate::compute::helpers::enhance::ContrastBase;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    base: &ContrastBase,
    factor: f64,
    selection: &StrategySelection,
) -> Result<RgbImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::contrast::execute_avx512f::<_, 3>(
        source, base, factor, selection,
    )
}
