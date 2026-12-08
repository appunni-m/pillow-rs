//! AVX-512F Convert-to-One strategy for little-endian I;16.

use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Luma, Mode};

type Samples = ImageBuffer<Luma<u16>, Vec<u16>>;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &Samples,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    avx512f::execute_i16_binary(source, selection, Mode::ImageI16L)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &Samples,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::convert::luma16::avx512f::execute(
        source,
        target,
        selection,
        Mode::ImageI16L,
    )
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &Samples,
    target: Mode,
    selection: StrategySelection,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    super::super::super::helpers::convert::luma16::avx512f::execute_palette_target(
        source,
        target,
        selection,
        Mode::ImageI16L,
    )
}
