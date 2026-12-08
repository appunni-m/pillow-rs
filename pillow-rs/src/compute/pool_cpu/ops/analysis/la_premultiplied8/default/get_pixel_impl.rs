use crate::compute::pool_cpu::ops::analysis::helpers::pixel_access;
use crate::error::PilError;
use crate::image::FormattedPixelValue;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Reads one pixel from this exact mode's native carrier.
pub(crate) fn execute(
    image: &GrayAlphaImage,
    x: u32,
    y: u32,
) -> Result<FormattedPixelValue, PilError> {
    pixel_access::components_u8_2(image, x, y)
}
