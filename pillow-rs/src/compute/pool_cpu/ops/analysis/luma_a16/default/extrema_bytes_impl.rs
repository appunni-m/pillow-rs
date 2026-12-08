// NO_PILLOW_SUPPORT: this Rust/JS byte-valued result is outside Pillow's typed extrema API.
use crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes;
use crate::compute::pool_cpu::ops::analysis::helpers::get_data::LumaA16Image;
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(image: &LumaA16Image) -> Result<Vec<(u8, u8)>, crate::error::PilError> {
    extrema_bytes::projected_u16_luma_alpha(extrema_bytes::logical_samples(image))
}
