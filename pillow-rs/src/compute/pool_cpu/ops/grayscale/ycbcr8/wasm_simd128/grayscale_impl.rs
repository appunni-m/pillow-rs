//! SIMD128 extraction of native YCbCr luma.

use super::super::super::helpers::wasm_luma;
use super::super::default::grayscale_impl as scalar;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    wasm_luma::execute_ycbcr(scalar::logical_source(input)?)
}
