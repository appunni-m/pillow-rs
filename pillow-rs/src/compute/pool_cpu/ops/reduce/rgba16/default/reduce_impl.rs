//! Native unsigned 16-bit reducer for exact ImageRgba16 storage.

use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-09; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &crate::raster::ImageBuffer<crate::raster::Rgba<u16>, Vec<u16>>,
    x_factor: u32,
    y_factor: u32,
) -> Result<DynamicImage, PilError> {
    if x_factor < 2 && y_factor < 2 {
        return Ok(DynamicImage::ImageRgba16(input.try_clone_owned()?));
    }
    super::super::super::helpers::native_samples::reduce_u16(input, x_factor, y_factor)
        .map(DynamicImage::ImageRgba16)
}
