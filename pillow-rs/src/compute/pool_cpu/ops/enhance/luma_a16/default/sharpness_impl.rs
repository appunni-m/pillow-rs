//! Default native ImageLumaA16 Sharpness implementation.

// NO_PILLOW_SUPPORT: native Sharpness execution extends Pillow for this mode.
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>,
    factor: f64,
) -> Result<crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness::execute_u16_image::<_, 2, 1>(
        source, factor,
    )
}
