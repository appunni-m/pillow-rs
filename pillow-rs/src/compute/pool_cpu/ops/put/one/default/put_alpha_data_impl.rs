//! Native bilevel-to-LA scalar mask insertion for `Mode::One`.

use super::super::super::helpers::{alpha_mask::MaskStrategy, put_alpha_data::AlphaDataInput};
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
    Ok(DynamicImage::ImageLumaA8(super::put_alpha_helper::mask(
        input.image,
        input.mask,
    )?))
}
