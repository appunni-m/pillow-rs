use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::compute::pool_cpu::ops::enhance::helpers::native;
use crate::error::PilError;
use crate::raster::RgbImage;

// NO_PILLOW_SUPPORT: Pillow's Brightness constructor fails while building its
// LAB blend base; this native byte strategy extends that operation.
// LAB stores A/B centered by 128 internally, so scale those public unsigned
// samples before restoring the centered carrier representation.
// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbImage, factor: f64) -> Result<RgbImage, PilError> {
    if factor == 1.0 {
        return source.try_clone_owned();
    }
    let alpha = factor as f32;
    let mut bytes = try_copy_bytes(source.as_raw())?;
    for pixel in bytes.chunks_exact_mut(3) {
        pixel[0] = native::blend_u8(0, pixel[0], alpha);
        pixel[1] = scale_chroma(pixel[1], alpha);
        pixel[2] = scale_chroma(pixel[2], alpha);
    }
    RgbImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("Brightness output dimensions were invalid".into()))
}

/// Scale one centered LAB chroma byte through Pillow's unsigned blend domain.
// VERIFY: source=reviewed@2026-12-12; allocation=n/a; parity=pending; benchmark=pending
#[inline]
fn scale_chroma(sample: u8, factor: f32) -> u8 {
    native::blend_u8(0, sample.wrapping_add(128), factor).wrapping_sub(128)
}
