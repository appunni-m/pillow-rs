use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::compute::pool_cpu::ops::analysis::helpers::get_data::Luma16Image;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &Luma16Image,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    bbox::u16_packed_samples_avx512f::<1>(image.as_raw(), image.width(), image.height(), selection)
}
