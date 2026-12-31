use crate::compute::helpers::enhance::ContrastBase;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayAlphaImage,
    base: &ContrastBase,
    factor: f64,
    selection: &StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::contrast::execute_avx512f::<_, 2>(
        source, base, factor, selection,
    )
}
