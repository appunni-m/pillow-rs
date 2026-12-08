use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(image: &super::super::Input) -> Result<DynamicImage, crate::error::PilError> {
    let output = super::super::super::helpers::pixel::flip_vertical_samples(image)?;
    Ok(DynamicImage::ImageLumaA16(output))
}
