use crate::compute::pool_cpu::ops::enhance::helpers::native;
use crate::error::PilError;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, factor: f64) -> Result<RgbaImage, PilError> {
    if factor == 1.0 {
        return source.try_clone_owned();
    }
    // Pillow's Brightness wrapper preserves only an uppercase `A` band.
    // The premultiplied `a` band is blended with the color samples.
    let bytes = native::scale_u8(source.as_raw(), 4, 4, factor)?;
    RgbaImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("Brightness output dimensions were invalid".into()))
}
