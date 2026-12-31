//! Default rgba16 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Rgba};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &ImageBuffer<Rgba<u16>, Vec<u16>>,
    request: ChopsRequest,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::default::execute_typed(image, request, DynamicImage::ImageRgba16)
}
