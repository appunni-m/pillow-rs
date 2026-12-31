use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::compute::pool_cpu::ops::analysis::helpers::get_data::Rgb16Image;

// NO_PILLOW_SUPPORT: native RGB16 GetBBox extends the internal raster API.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &Rgb16Image,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    bbox::u16_packed_samples_avx512f::<3>(image.as_raw(), image.width(), image.height(), selection)
}
