//! Native float reducer for exact ImageRgba32F storage.

use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &crate::raster::Rgba32FImage,
    x_factor: u32,
    y_factor: u32,
) -> Result<DynamicImage, PilError> {
    if x_factor < 2 && y_factor < 2 {
        return Ok(DynamicImage::ImageRgba32F(input.try_clone_owned()?));
    }
    super::super::super::helpers::native_samples::reduce_f32(input, x_factor, y_factor)
        .map(DynamicImage::ImageRgba32F)
}
