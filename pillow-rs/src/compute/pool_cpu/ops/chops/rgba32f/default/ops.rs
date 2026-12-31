//! Default rgba32f ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, Rgba32FImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &Rgba32FImage,
    request: ChopsRequest,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::default::execute_typed(image, request, DynamicImage::ImageRgba32F)
}
