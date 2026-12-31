//! Default palette8 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &GrayImage,
    request: ChopsRequest,
    other: Option<&DynamicImage>,
) -> Result<DynamicImage, PilError> {
    match request {
        ChopsRequest::Binary(operation) => execute_binary(image, other, operation),
        _ => super::super::super::helpers::default::execute_typed(
            image,
            request,
            DynamicImage::ImagePalette8,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_binary(
    image: &GrayImage,
    other: Option<&DynamicImage>,
    operation: super::super::super::helpers::binary::BinaryOperation,
) -> Result<DynamicImage, PilError> {
    let other = match other {
        Some(
            DynamicImage::One(other)
            | DynamicImage::ImageLuma8(other)
            | DynamicImage::ImagePalette8(other),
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
    Ok(DynamicImage::ImagePalette8(output))
}
