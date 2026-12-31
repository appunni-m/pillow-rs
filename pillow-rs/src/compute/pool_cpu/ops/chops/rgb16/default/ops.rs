//! Default rgb16 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Rgb};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
// Scope: preserve the exact RGB16 carrier through shared Default Chops dispatch.
pub(crate) fn execute(
    image: &ImageBuffer<Rgb<u16>, Vec<u16>>,
    request: ChopsRequest,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::default::execute_typed(image, request, DynamicImage::ImageRgb16)
}
