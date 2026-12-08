//! Native f32 kernel for ImageRgba32F.

use crate::pipeline::ResampleFilter;
use crate::raster::Rgba32FImage;

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &Rgba32FImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: super::super::super::helpers::typed_nearest::BoxBounds,
) -> Result<Rgba32FImage, crate::error::PilError> {
    super::super::super::helpers::typed_f32::resize_with_alpha(input, width, height, filter, bounds)
}
