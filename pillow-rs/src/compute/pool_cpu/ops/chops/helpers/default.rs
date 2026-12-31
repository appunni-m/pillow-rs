//! Shared Default request dispatch for typed ImageChops mode strategies.

use crate::error::PilError;
use crate::raster::DynamicImage;
use crate::raster::buffer::ImageBuffer;
use crate::raster::traits::Pixel;

use super::super::ops::ChopsRequest;
use super::unary::InvertSample;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
// Scope: preserve the mode-owned carrier while routing Default Chops requests.
pub(crate) fn execute_typed<P, Wrap>(
    image: &ImageBuffer<P, Vec<P::Subpixel>>,
    request: ChopsRequest,
    wrap: Wrap,
) -> Result<DynamicImage, PilError>
where
    P: Pixel,
    P::Subpixel: Copy + InvertSample,
    Wrap: FnOnce(ImageBuffer<P, Vec<P::Subpixel>>) -> DynamicImage,
{
    match request {
        ChopsRequest::Constant(value) => {
            super::unary::constant(image.width(), image.height(), value)
        }
        ChopsRequest::Offset { x, y } => super::offset::offset_pixels(image, x, y).map(wrap),
        ChopsRequest::Duplicate => image.try_clone_owned().map(wrap),
        ChopsRequest::Invert => super::unary::invert(image).map(wrap),
        ChopsRequest::Binary(_) => Err(PilError::InternalError(
            "Chops binary request bypassed its exact-mode strategy".into(),
        )),
    }
}
