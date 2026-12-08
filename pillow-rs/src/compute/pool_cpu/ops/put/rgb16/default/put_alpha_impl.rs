//! Original constant alpha semantics for `ImageRgb16`.

use super::super::super::helpers::put_alpha::{self as helpers, AlphaInput};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::Rgb<u16>, Vec<u16>>;
pub(crate) type Kernel<'a> = AlphaInput<'a, crate::raster::Rgb<u16>>;

#[inline]
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn prepare(image: &Input, alpha: u8) -> Kernel<'_> {
    AlphaInput { image, alpha }
}

#[inline]
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    let alpha = helpers::alpha_u8_to_u16(input.alpha);
    Ok(DynamicImage::ImageRgba16(helpers::rgb16_with_alpha(
        input.image,
        alpha,
    )?))
}
