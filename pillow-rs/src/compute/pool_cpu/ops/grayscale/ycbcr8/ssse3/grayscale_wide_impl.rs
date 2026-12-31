//! 32-bit x86 ssse3 gathers native Y samples without changing mode or layout.

use super::super::default::grayscale_impl as scalar;
use crate::compute::pool_cpu::helpers::channel::wide as channel;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: scalar::Kernel<'_>,
) -> Result<(Vec<u8>, u64, u64), crate::error::PilError> {
    channel::gather::<3, 0>(scalar::logical_source(input)?)
}
