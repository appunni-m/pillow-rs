//! AVX-512F L-mode Autocontrast strategy.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &GrayImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::autocontrast_avx512f::apply_luma(
        input, lut, selection,
    )
}
