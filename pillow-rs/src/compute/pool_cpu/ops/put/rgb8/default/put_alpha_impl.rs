//! Original constant alpha semantics for `ImageRgb8`.

use super::super::super::helpers::put_alpha::{self as helpers, AlphaInput};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::RgbImage;
pub(crate) type Kernel<'a> = AlphaInput<'a, crate::raster::Rgb<u8>>;

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(image: &Input, alpha: u8) -> Kernel<'_> {
    AlphaInput { image, alpha }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    Ok(DynamicImage::ImageRgba8(helpers::rgb_constant(
        input.image,
        input.alpha,
    )?))
}
