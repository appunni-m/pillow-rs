//! AVX-512F ImageChops inversion for the exact signed ImageI32 mode.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::RgbaImage;

// NO_PILLOW_SUPPORT: ImageChops I inversion extends Pillow with native sample-byte inversion.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &RgbaImage,
    selection: &StrategySelection,
) -> Result<RgbaImage, PilError> {
    super::super::super::helpers::vector::execute_invert_avx512f(input, selection)
}
