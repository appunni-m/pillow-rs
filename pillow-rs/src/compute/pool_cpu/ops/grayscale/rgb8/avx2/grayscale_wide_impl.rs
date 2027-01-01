//! Native RGB8 AVX2 grayscale strategy for 32-bit x86.

use super::super::super::helpers::x86_luma::avx2;
use super::super::default::grayscale_impl as scalar;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    // SAFETY: the x86 AVX2 strategy requires a build with AVX2 enabled.
    #[allow(unsafe_code)]
    unsafe {
        avx2::execute_rgb(input.samples)
    }
}
