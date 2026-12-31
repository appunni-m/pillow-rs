use crate::compute::helpers::enhance::ContrastBase;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbaImage,
    base: &ContrastBase,
    factor: f64,
    selection: &StrategySelection,
) -> Result<RgbaImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::contrast::execute_avx512f::<_, 4>(
        source, base, factor, selection,
    )
}
