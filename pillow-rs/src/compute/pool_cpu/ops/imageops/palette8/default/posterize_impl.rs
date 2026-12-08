//! Default Posterize strategy over native palette indices.

// NO_PILLOW_SUPPORT: Pillow transforms P palette entries; this Rust route transforms indices.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, bits: u8) -> Result<DynamicImage, PilError> {
    let mask = !((1u8 << (8 - bits)) - 1);
    let pixel_bytes =
        crate::checked_dims::CheckedDims::new_allow_empty(input.width(), input.height(), 1)?
            .total_bytes();
    let mut output = input.try_clone_owned()?;
    if output.as_raw().len() < pixel_bytes {
        return Err(PilError::InternalError(
            "posterize P buffer shorter than image dimensions".into(),
        ));
    }
    for sample in &mut output.as_mut()[..pixel_bytes] {
        *sample &= mask;
    }
    Ok(DynamicImage::ImagePalette8(output))
}
