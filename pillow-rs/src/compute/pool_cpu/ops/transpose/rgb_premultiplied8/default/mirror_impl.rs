use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(image: &super::super::Input) -> Result<DynamicImage, PilError> {
    let (width, height) = image.dimensions();
    let output = super::super::super::helpers::pixel::flip_horizontal_bytes::<4>(
        image.as_raw(),
        width,
        height,
    )?
    .and_then(|pixels| super::super::Input::from_raw(width, height, pixels))
    .map(Ok)
    .unwrap_or_else(|| super::super::super::helpers::pixel::flip_horizontal_samples(image))?;
    Ok(DynamicImage::ImageRgbPremultiplied8(output))
}
