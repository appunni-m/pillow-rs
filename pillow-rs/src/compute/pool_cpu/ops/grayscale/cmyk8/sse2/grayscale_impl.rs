//! CMYK sse2 strategy with validated native storage.

use super::super::super::helpers::x86_luma::sse2;
use super::super::default::grayscale_impl as scalar;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn dimensions(input: &Kernel<'_>) -> (u32, u32) {
    input.input.dimensions()
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<(Vec<u8>, u64, u64), crate::error::PilError> {
    sse2::execute_cmyk(input.samples)
}
