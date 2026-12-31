//! AVX-512F projection adapter for CMYK8.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{Mode, RgbaImage};

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbaImage,
    selection: &StrategySelection,
) -> Result<super::super::super::helpers::projection::ProjectionOutput, PilError> {
    super::super::super::helpers::projection_avx512f::execute(
        image.as_raw().as_slice(),
        image.width(),
        image.height(),
        Mode::ImageCmyk8,
        4,
        selection,
    )
}
