//! Default rgba8 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &DynamicImage,
    request: ChopsRequest,
    other: Option<&DynamicImage>,
) -> Result<DynamicImage, PilError> {
    match request {
        ChopsRequest::Offset { x, y } => execute_offset(image, x, y),
        ChopsRequest::Binary(operation) => execute_binary(image, other, operation),
        ChopsRequest::Invert => execute_invert(image),
        _ => super::super::super::ops::execute_shared(image, request),
    }
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
fn execute_binary(
    image: &DynamicImage,
    other: Option<&DynamicImage>,
    operation: super::super::super::helpers::binary::BinaryOperation,
) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageRgba8(buffer) = image else {
        return Err(PilError::InternalError(
            "Chops mode strategy received a different raster variant".into(),
        ));
    };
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
    let output = super::super::super::helpers::binary::execute(buffer, other, operation)?;
    Ok(DynamicImage::ImageRgba8(output))
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn execute_offset(image: &DynamicImage, x: i32, y: i32) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageRgba8(buffer) = image else {
        return Err(PilError::InternalError(
            "Chops mode strategy received a different raster variant".into(),
        ));
    };
    let output = super::super::super::helpers::offset::offset_pixels(buffer, x, y)?;
    Ok(DynamicImage::ImageRgba8(output))
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute_fused(
    image: &RgbaImage,
    other: &RgbaImage,
) -> Result<super::super::super::helpers::fusion::FusedChopsOutput, PilError> {
    super::super::super::helpers::fusion::execute_default(image, other)
        .map(|output| output.map_image(DynamicImage::ImageRgba8))
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
fn execute_invert(image: &DynamicImage) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageRgba8(buffer) = image else {
        return Err(PilError::InternalError(
            "Chops mode strategy received a different raster variant".into(),
        ));
    };
    super::super::super::helpers::unary::invert(buffer).map(DynamicImage::ImageRgba8)
}
