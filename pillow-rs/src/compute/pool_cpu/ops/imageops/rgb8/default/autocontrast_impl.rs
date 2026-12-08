//! Serial Autocontrast implementation for Pillow's native RGB mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &RgbImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 {
        return Ok(DynamicImage::ImageRgb8(input.try_clone_owned()?));
    }
    let pixel_bytes = crate::checked_dims::CheckedDims::new(width, height, 3)?.total_bytes();
    if input.as_raw().len() < pixel_bytes {
        return Err(PilError::InternalError(
            "autocontrast RGB buffer shorter than image dimensions".into(),
        ));
    }
    if super::super::super::helpers::histogram::lut_is_identity(lut, 3) {
        return Ok(DynamicImage::ImageRgb8(input.try_clone_owned()?));
    }
    let mut output = input.try_clone_owned()?;
    for (source, destination) in input.as_raw()[..pixel_bytes]
        .chunks_exact(3)
        .zip(output.as_mut()[..pixel_bytes].chunks_exact_mut(3))
    {
        destination[0] = lut[usize::from(source[0])];
        destination[1] = lut[256 + usize::from(source[1])];
        destination[2] = lut[512 + usize::from(source[2])];
    }
    Ok(DynamicImage::ImageRgb8(output))
}
