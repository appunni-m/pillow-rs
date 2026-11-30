use crate::compute::pool_cpu::ops::enhance::helpers::color_saturation::{self, BASE_RGBX};
use crate::error::PilError;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2026-12-01; parity=pass@rgbx-color-neon-4cases; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, factor: f64) -> Result<RgbaImage, PilError> {
    color_saturation::execute_vector::<_, 4, BASE_RGBX>(source, factor)
}
