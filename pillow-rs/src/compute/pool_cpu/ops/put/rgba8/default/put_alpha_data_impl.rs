//! Original image-backed alpha semantics for `ImageRgba8`.

use super::super::super::helpers::{
    alpha_mask::MaskStrategy,
    put_alpha_data::{self as helpers, AlphaDataInput},
};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::RgbaImage;
pub(crate) type Kernel<'a> = AlphaDataInput<'a, crate::raster::Rgba<u8>>;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(image: &'a Input, mask: MaskStrategy<'a>) -> Kernel<'a> {
    AlphaDataInput { image, mask }
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    if let Some(mask) = helpers::native_mask(&input) {
        return Ok(DynamicImage::ImageRgba8(helpers::native_rgba_mask(
            input.image,
            mask,
        )?));
    }
    Ok(DynamicImage::ImageRgba8(helpers::rgba_mask(
        input.image,
        input.mask,
    )?))
}
