//! AVX-512F P-to-One conversion.

use crate::compute::registry::support::{PaletteInput, StrategySelection};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &GrayImage,
    palette: PaletteInput<'_>,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f::execute_palette8_binary(
        source, palette, selection,
    )
}
