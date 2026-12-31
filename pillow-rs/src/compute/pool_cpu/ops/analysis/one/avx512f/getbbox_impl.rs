use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &GrayImage,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    bbox::byte_pixels_avx512f::<1>(image.as_raw(), image.width(), image.height(), selection)
}
