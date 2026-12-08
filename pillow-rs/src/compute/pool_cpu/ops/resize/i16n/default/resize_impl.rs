//! Native u16 kernel for the ImageI16N byte-order strategy.

use crate::pipeline::ResampleFilter;
use crate::raster::{ImageBuffer, Luma};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &ImageBuffer<Luma<u16>, Vec<u16>>,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: super::super::super::helpers::typed_nearest::BoxBounds,
) -> Result<ImageBuffer<Luma<u16>, Vec<u16>>, crate::error::PilError> {
    super::super::super::helpers::luma16::resize::<{ super::super::ops::RESIZE_IS_BIG_ENDIAN }>(
        input, width, height, filter, bounds,
    )
}
