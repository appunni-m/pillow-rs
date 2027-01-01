//! SSSE3 extraction of the native luma byte from LA pixels.

use super::super::default::grayscale_impl as scalar;
use crate::compute::pool_cpu::helpers::channel::ssse3;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    // SAFETY: this strategy requires SSSE3 and the prepared kernel has two bytes per pixel.
    #[allow(unsafe_code)]
    unsafe {
        ssse3::gather_interleaved_channel_ssse3(input.samples, 2, 0)
    }
}
