//! Serial Solarize implementation for Pillow's native L mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, threshold: u8) -> Result<DynamicImage, PilError> {
    let pixel_bytes =
        crate::checked_dims::CheckedDims::new_allow_empty(input.width(), input.height(), 1)?
            .total_bytes();
    let mut output = input.try_clone_owned()?;
    if output.as_raw().len() < pixel_bytes {
        return Err(PilError::InternalError(
            "solarize L buffer shorter than image dimensions".into(),
        ));
    }
    for sample in &mut output.as_mut()[..pixel_bytes] {
        if *sample >= threshold {
            *sample = u8::MAX - *sample;
        }
    }
    Ok(DynamicImage::ImageLuma8(output))
}
