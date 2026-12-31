use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::GrayAlphaImage;
use crate::raster::buffer::HiddenPixelLanes;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &GrayAlphaImage,
    alpha_only: bool,
    hidden_lanes: Option<&HiddenPixelLanes>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    bbox::u8_pairs_avx512f(image, alpha_only, hidden_lanes, selection)
}
