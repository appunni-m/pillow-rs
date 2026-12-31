//! Original image-backed alpha semantics for `ImagePalette8`.

use super::super::super::helpers::{
    alpha_mask::MaskStrategy,
    put_alpha_data::{self as helpers, AlphaDataInput},
};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::GrayImage;
pub(crate) type Kernel<'a> = AlphaDataInput<'a, crate::raster::Luma<u8>>;

#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(image: &'a Input, mask: MaskStrategy<'a>) -> Kernel<'a> {
    AlphaDataInput { image, mask }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    Ok(DynamicImage::ImagePaletteAlpha8(helpers::luma_mask(
        input.image,
        input.mask,
        crate::raster::Mode::ImagePaletteAlpha8,
    )?))
}
