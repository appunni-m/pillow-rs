use crate::compute::pool_cpu::ops::analysis::helpers::pixel_access;
use crate::error::PilError;
use crate::image::FormattedPixelValue;
use crate::raster::Rgba32FImage;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
// NO_PILLOW_SUPPORT: this internal high-depth identity has no Pillow GetPixel mode.
/// Reads one pixel from this exact mode's native carrier.
pub(crate) fn execute(
    image: &Rgba32FImage,
    x: u32,
    y: u32,
) -> Result<FormattedPixelValue, PilError> {
    pixel_access::components_f32_4(image, x, y)
}
