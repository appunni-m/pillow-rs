//! Native RGBa ssse3 grayscale strategy.

use super::super::super::helpers::x86_luma::ssse3;
use super::super::default::grayscale_impl as scalar;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    ssse3::execute_premultiplied(input.samples)
}
