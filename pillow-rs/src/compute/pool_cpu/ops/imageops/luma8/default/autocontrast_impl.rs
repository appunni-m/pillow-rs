//! Serial Autocontrast implementation for Pillow's native L mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 {
        return Ok(DynamicImage::ImageLuma8(input.try_clone_owned()?));
    }
    let source = input.as_raw();
    let pixel_bytes = crate::checked_dims::CheckedDims::new(width, height, 1)?.total_bytes();
    if source.len() < pixel_bytes {
        return Err(PilError::InternalError(
            "autocontrast L buffer shorter than image dimensions".into(),
        ));
    }
    if super::super::super::helpers::histogram::lut_is_identity(lut, 1) {
        return Ok(DynamicImage::ImageLuma8(input.try_clone_owned()?));
    }
    let source = &source[..pixel_bytes];
    let mut output = input.try_clone_owned()?;
    let destination = &mut output.as_mut()[..pixel_bytes];
    for (destination, &sample) in destination.iter_mut().zip(source) {
        *destination = lut[usize::from(sample)];
    }
    Ok(DynamicImage::ImageLuma8(output))
}
