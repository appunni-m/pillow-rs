//! AVX-512F PA-to-One conversion.

use crate::compute::registry::support::{PaletteInput, StrategySelection};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f::execute_palette_alpha8_binary(
        source,
        palette,
        selection,
    )
}
