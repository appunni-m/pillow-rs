//! Default rgb8 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
// Scope: RGB Default ChopsAdd typed three-byte route and hidden-lane handoff.
pub(crate) fn execute(
    image: &RgbImage,
    request: ChopsRequest,
    other: Option<&DynamicImage>,
) -> Result<DynamicImage, PilError> {
    match request {
        ChopsRequest::Binary(operation) => execute_binary(image, other, operation),
        _ => super::super::super::helpers::default::execute_typed(
            image,
            request,
            DynamicImage::ImageRgb8,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
// Scope: RGB Default ChopsAdd visible-channel dispatch.
fn execute_binary(
    image: &RgbImage,
    other: Option<&DynamicImage>,
    operation: super::super::super::helpers::binary::BinaryOperation,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::three_band::execute(image, other, operation)
        .map(DynamicImage::ImageRgb8)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute_fused(
    image: &RgbImage,
    other: &RgbImage,
) -> Result<super::super::super::helpers::fusion::FusedChopsOutput, PilError> {
    super::super::super::helpers::fusion::execute_default(image, other)
        .map(|output| output.map_image(DynamicImage::ImageRgb8))
}
