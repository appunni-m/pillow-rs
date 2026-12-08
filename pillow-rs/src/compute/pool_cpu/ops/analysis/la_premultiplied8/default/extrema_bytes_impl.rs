use crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes;
use crate::raster::GrayAlphaImage;
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(image: &GrayAlphaImage) -> Result<Vec<(u8, u8)>, crate::error::PilError> {
    extrema_bytes::byte_bands_2(extrema_bytes::logical_samples(image))
}
