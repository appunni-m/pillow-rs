use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::compute::pool_cpu::ops::analysis::helpers::get_data::Rgba16Image;

// NO_PILLOW_SUPPORT: this internal raster identity uses native AVX-512F GetBBox.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &Rgba16Image,
    alpha_only: bool,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    bbox::u16_samples_avx512f::<4>(
        image.as_raw(),
        image.width(),
        image.height(),
        alpha_only,
        selection,
    )
}
