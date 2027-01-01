//! Default native ImageRgbPremultiplied8 Sharpness implementation.

// Pillow exposes RGBa's alpha band as lowercase `a`, so Sharpness filters all
// four stored channels; unlike RGBA, it does not restore alpha after filtering.
// TODO(pillow-rs#3ptb): add this direct route to frozen source-comparison cases.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::RgbaImage,
    factor: f64,
) -> Result<crate::raster::RgbaImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness::execute_u8_image::<_, 4, 4>(
        source, factor,
    )
}
