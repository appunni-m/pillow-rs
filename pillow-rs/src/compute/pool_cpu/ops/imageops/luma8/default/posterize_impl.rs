//! Serial Posterize implementation for Pillow's native L mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, bits: u8) -> Result<DynamicImage, PilError> {
    let mask = !((1u8 << (8 - bits)) - 1);
    let mut output = input.try_clone_owned()?;
    let pixel_bytes =
        crate::checked_dims::CheckedDims::new_allow_empty(input.width(), input.height(), 1)?
            .total_bytes();
    if output.as_raw().len() < pixel_bytes {
        return Err(PilError::InternalError(
            "posterize L buffer shorter than image dimensions".into(),
        ));
    }
    for sample in &mut output.as_mut()[..pixel_bytes] {
        *sample &= mask;
    }
    Ok(DynamicImage::ImageLuma8(output))
}
