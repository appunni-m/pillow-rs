//! Identity-only reducer for exact ImagePalette8 palette semantics.

use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &crate::raster::GrayImage) -> Result<DynamicImage, PilError> {
    Ok(DynamicImage::ImagePalette8(input.try_clone_owned()?))
}
