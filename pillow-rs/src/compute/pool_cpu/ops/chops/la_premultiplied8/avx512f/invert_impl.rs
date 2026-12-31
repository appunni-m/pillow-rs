use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &GrayAlphaImage,
    selection: &StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    super::super::super::helpers::vector::execute_invert_avx512f(image, selection)
}
