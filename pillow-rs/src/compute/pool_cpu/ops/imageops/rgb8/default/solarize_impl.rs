//! Serial Solarize implementation for native RGB samples.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &RgbImage, threshold: u8) -> Result<DynamicImage, PilError> {
    let pixel_bytes =
        crate::checked_dims::CheckedDims::new_allow_empty(input.width(), input.height(), 3)?
            .total_bytes();
    let mut output = input.try_clone_owned()?;
    if output.as_raw().len() < pixel_bytes {
        return Err(PilError::InternalError(
            "solarize RGB buffer shorter than image dimensions".into(),
        ));
    }
    for sample in &mut output.as_mut()[..pixel_bytes] {
        if *sample >= threshold {
            *sample = u8::MAX - *sample;
        }
    }
    Ok(DynamicImage::ImageRgb8(output))
}
