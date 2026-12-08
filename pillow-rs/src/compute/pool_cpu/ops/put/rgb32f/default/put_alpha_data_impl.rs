//! Original image-backed alpha semantics for `ImageRgb32F`.

use super::super::super::helpers::{
    alpha_mask::MaskStrategy,
    put_alpha_data::{self as helpers, AlphaDataInput},
};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::Rgb32FImage;
pub(crate) type Kernel<'a> = AlphaDataInput<'a, crate::raster::Rgb<f32>>;

#[inline]
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(image: &'a Input, mask: MaskStrategy<'a>) -> Kernel<'a> {
    AlphaDataInput { image, mask }
}

#[inline]
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    Ok(DynamicImage::ImageRgba32F(helpers::rgb32f_mask(
        input.image,
        input.mask,
    )?))
}
