// NO_PILLOW_SUPPORT: ImageRgba16 is an internal native raster identity.
use crate::compute::pool_cpu::ops::enhance::helpers::native;
use crate::error::PilError;
use crate::raster::ImageBuffer;

type Image = ImageBuffer<crate::raster::Rgba<u16>, Vec<u16>>;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(source: &Image, factor: f64) -> Result<Image, PilError> {
    if factor == 1.0 {
        return source.try_clone_owned();
    }
    let mut output = source.try_clone_owned()?;
    native::scale_u16(output.as_mut(), 4, 3, factor);
    Ok(output)
}
