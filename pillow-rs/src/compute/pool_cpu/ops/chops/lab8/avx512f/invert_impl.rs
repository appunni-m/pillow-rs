use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbImage,
    selection: &StrategySelection,
) -> Result<RgbImage, PilError> {
    super::super::super::helpers::vector::execute_invert_avx512f(image, selection)
}
