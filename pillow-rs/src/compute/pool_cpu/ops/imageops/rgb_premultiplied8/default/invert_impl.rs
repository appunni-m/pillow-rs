//! Serial bytewise inversion for this exact image mode.

use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn execute(input: &super::super::Input) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    let pixels =
        super::super::super::helpers::pixel::invert_bytes(input.as_raw(), width, height, 4)?;
    let output = super::super::Input::from_raw(width, height, pixels)
        .ok_or_else(|| PilError::InternalError("invert RGBA buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageRgbPremultiplied8(output))
}
