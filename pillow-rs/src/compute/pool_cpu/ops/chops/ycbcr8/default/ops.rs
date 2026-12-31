//! Default ycbcr8 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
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
            DynamicImage::ImageYCbCr8,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_binary(
    image: &RgbImage,
    other: Option<&DynamicImage>,
    operation: super::super::super::helpers::binary::BinaryOperation,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::three_band::execute(image, other, operation)
        .map(DynamicImage::ImageYCbCr8)
}
