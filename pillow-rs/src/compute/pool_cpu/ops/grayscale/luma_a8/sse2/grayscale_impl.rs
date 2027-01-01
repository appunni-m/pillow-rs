//! SSE2 extraction of the native luma byte from LA pixels.

use super::super::default::grayscale_impl as scalar;
use crate::compute::pool_cpu::helpers::{allocation::try_filled_buffer, channel::sse2};
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    let mut output = try_filled_buffer(input.dimensions.total_pixels(), 0u8)?;
    let (blocks, tail) = sse2::extract_interleaved_channel_into(input.samples, &mut output, 2, 0)?;
    Ok((output, blocks, tail))
}
