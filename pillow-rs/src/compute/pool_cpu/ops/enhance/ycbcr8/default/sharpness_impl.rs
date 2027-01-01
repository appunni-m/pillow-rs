//! Default native ImageYCbCr8 Sharpness implementation.

// TODO(pillow-rs#3ptb): add this direct route to frozen source-comparison cases.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::RgbImage,
    factor: f64,
) -> Result<crate::raster::RgbImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness::execute_u8_image::<_, 3, 3>(
        source, factor,
    )
}
