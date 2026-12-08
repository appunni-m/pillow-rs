//! AVX-512F RGBA32F-to-One threshold strategy.

use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f::high_depth;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Rgba};

type Source = ImageBuffer<Rgba<f32>, Vec<f32>>;

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &Source,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    high_depth::execute_rgba32f(source, selection)
}
