//! AVX-512F LA16-to-One threshold strategy.

use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f::high_depth;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, LumaA};

type Source = ImageBuffer<LumaA<u16>, Vec<u16>>;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &Source,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    high_depth::execute_luma_a16(source, selection)
}
