//! Native f32 kernel for ImageRgb32F.

use crate::pipeline::ResampleFilter;
use crate::raster::Rgb32FImage;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &Rgb32FImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: super::super::super::helpers::typed_nearest::BoxBounds,
) -> Result<Rgb32FImage, crate::error::PilError> {
    super::super::super::helpers::typed_f32::resize(input, width, height, filter, bounds)
}
