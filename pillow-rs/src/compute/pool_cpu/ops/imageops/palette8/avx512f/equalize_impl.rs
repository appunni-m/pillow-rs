//! AVX-512F Equalize strategy after Pillow's P-to-RGB palette expansion.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: RgbImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::equalize_avx512f::apply_rgb_in_place(
        input, lut, selection,
    )
}
