use crate::compute::pool_cpu::ops::analysis::helpers::pixel_access;
use crate::error::PilError;
use crate::image::FormattedPixelValue;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Reads one pixel from this exact mode's native carrier.
pub(crate) fn execute(image: &RgbImage, x: u32, y: u32) -> Result<FormattedPixelValue, PilError> {
    let FormattedPixelValue::Components(components) = pixel_access::components_u8_3(image, x, y)?
    else {
        return Err(PilError::InternalError(
            "LAB GetPixel strategy received a non-component pixel".into(),
        ));
    };
    Ok(FormattedPixelValue::Components(components))
}
