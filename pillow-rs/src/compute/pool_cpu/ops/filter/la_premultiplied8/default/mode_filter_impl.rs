use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage};

// Pillow's public Image.filter splits multiband input into L bands, applies
// ModeFilter to each, then merges; this mode-owned kernel fuses those passes.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute(image: &GrayAlphaImage, size: u32) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::filter::helpers::mode_filter::execute::<_, 2>(image, size)
        .map(DynamicImage::ImageLaPremultiplied8)
}
