//! Default native ImageLaPremultiplied8 Sharpness implementation.

use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::GrayAlphaImage,
    factor: f64,
) -> Result<crate::raster::GrayAlphaImage, PilError> {
    // Pillow's `La` enhancer filters lowercase alpha; only uppercase `A` is restored.
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness::execute_u8_image::<_, 2, 2>(
        source, factor,
    )
}
