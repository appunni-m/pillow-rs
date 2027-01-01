//! Original RGB wide loop in the wasm_simd128 build configuration.

use super::super::super::helpers::wasm_luma;
use super::super::default::grayscale_impl as scalar;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    wasm_luma::execute::<3, false, false>(input.samples)
}
