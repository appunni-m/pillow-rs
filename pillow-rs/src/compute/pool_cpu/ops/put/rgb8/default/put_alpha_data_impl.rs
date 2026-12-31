//! Original image-backed alpha semantics for `ImageRgb8`.

use super::super::super::helpers::{
    alpha_mask::MaskStrategy,
    put_alpha_data::{self as helpers, AlphaDataInput},
};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::RgbImage;
pub(crate) type Kernel<'a> = AlphaDataInput<'a, crate::raster::Rgb<u8>>;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(image: &'a Input, mask: MaskStrategy<'a>) -> Kernel<'a> {
    AlphaDataInput { image, mask }
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    Ok(DynamicImage::ImageRgba8(helpers::native_rgb_mask(
        input.image,
        input.mask,
    )?))
}
