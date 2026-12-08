//! AVX-512F RGBA-to-One conversion.

use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f::execute_rgba_binary(
        source,
        selection,
        Mode::ImageRgba8,
    )
}
