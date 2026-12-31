use crate::compute::pool_cpu::ops::enhance::helpers::color_saturation::{self, BASE_RGBX};
use crate::error::PilError;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbaImage,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    color_saturation::avx512f::execute::<_, 4, BASE_RGBX>(source, factor, selection)
}
