//! Default luma_a8 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &GrayAlphaImage,
    request: ChopsRequest,
    other: Option<&DynamicImage>,
) -> Result<DynamicImage, PilError> {
    match request {
        ChopsRequest::Binary(operation) => execute_binary(image, other, operation),
        _ => super::super::super::helpers::default::execute_typed(
            image,
            request,
            DynamicImage::ImageLumaA8,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_binary(
    image: &GrayAlphaImage,
    other: Option<&DynamicImage>,
    operation: super::super::super::helpers::binary::BinaryOperation,
) -> Result<DynamicImage, PilError> {
    let other = match other {
        Some(
            DynamicImage::ImageLumaA8(other)
            | DynamicImage::ImageLaPremultiplied8(other)
            | DynamicImage::ImagePaletteAlpha8(other),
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
    Ok(DynamicImage::ImageLumaA8(output))
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute_fused(
    image: &GrayAlphaImage,
    other: &GrayAlphaImage,
) -> Result<super::super::super::helpers::fusion::FusedChopsOutput, PilError> {
    super::super::super::helpers::fusion::execute_default(image, other)
        .map(|output| output.map_image(DynamicImage::ImageLumaA8))
}
