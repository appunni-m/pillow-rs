//! Original constant alpha semantics for `ImagePaletteAlpha8`.

use super::super::super::helpers::put_alpha::{self as helpers, AlphaInput};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::GrayAlphaImage;
pub(crate) type Kernel<'a> = AlphaInput<'a, crate::raster::LumaA<u8>>;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(image: &Input, alpha: u8) -> Kernel<'_> {
    AlphaInput { image, alpha }
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    // Preserve indices independently of the wrapper's retained palette.
    Ok(DynamicImage::ImagePaletteAlpha8(
        helpers::replace_luma_alpha(input.image, input.alpha)?,
    ))
}
