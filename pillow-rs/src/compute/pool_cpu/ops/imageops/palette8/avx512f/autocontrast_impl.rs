//! AVX-512F Autocontrast strategy over native palette indices.

// NO_PILLOW_SUPPORT: this direct Rust extension transforms P indices; Pillow's
// ImageOps wrapper keeps its separate palette-entry behavior.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &GrayImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::autocontrast_avx512f::apply_palette(
        input, lut, selection,
    )
}
