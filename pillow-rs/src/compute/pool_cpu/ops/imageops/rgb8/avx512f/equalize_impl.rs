//! AVX-512F RGB-mode Equalize strategy.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &RgbImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::equalize_avx512f::apply_rgb(
        input, lut, selection,
    )
}
