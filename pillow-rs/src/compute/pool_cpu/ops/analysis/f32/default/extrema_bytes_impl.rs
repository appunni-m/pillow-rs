// NO_PILLOW_SUPPORT: this Rust/JS byte-valued result is outside Pillow's typed extrema API.
use crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes;
use crate::raster::RgbaImage;
// VERIFY: source=reviewed@2026-12-10; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(image: &RgbaImage) -> Result<Vec<(u8, u8)>, crate::error::PilError> {
    extrema_bytes::byte_bands_4(extrema_bytes::logical_samples(image))
}
