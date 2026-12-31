//! Default rgb_premultiplied8 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbaImage,
    request: ChopsRequest,
    other: Option<&DynamicImage>,
) -> Result<DynamicImage, PilError> {
    match request {
        ChopsRequest::Binary(operation) => execute_binary(image, other, operation),
        _ => super::super::super::helpers::default::execute_typed(
            image,
            request,
            DynamicImage::ImageRgbPremultiplied8,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_binary(
    image: &RgbaImage,
    other: Option<&DynamicImage>,
    operation: super::super::super::helpers::binary::BinaryOperation,
) -> Result<DynamicImage, PilError> {
    let other = match other {
        Some(
            DynamicImage::ImageRgba8(other)
            | DynamicImage::ImageCmyk8(other)
            | DynamicImage::ImageRgbPremultiplied8(other)
            | DynamicImage::ImageRgbx8(other),
        ) => other,
        Some(_) => {
            return Err(PilError::InternalError(
                "Chops binary strategy received a different secondary raster variant".into(),
            ));
        }
        None => {
            return Err(PilError::InternalError(
                "Chops binary plan lost its secondary image".into(),
            ));
        }
    };
    let output = super::super::super::helpers::binary::execute(image, other, operation)?;
    Ok(DynamicImage::ImageRgbPremultiplied8(output))
}
