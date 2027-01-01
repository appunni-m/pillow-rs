use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2027-01-01/bbox-mode-lanes; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbaImage,
    _alpha_only: bool,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    bbox::four_byte8_avx512f(
        image.as_raw(),
        image.width(),
        image.height(),
        false,
        selection,
    )
}
