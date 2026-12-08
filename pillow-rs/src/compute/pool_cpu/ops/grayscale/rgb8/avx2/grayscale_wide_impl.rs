//! Original RGB wide loop in the 32-bit x86 AVX2 build configuration.

use super::super::super::helpers::interleaved::grayscale_interleaved;
use super::super::default::grayscale_impl as scalar;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(input: scalar::Kernel<'_>) -> Result<(Vec<u8>, u64, u64), PilError> {
    let output = grayscale_interleaved::<3>(input.input.as_raw())?;
    Ok((
        output,
        input.dimensions.total_pixels().div_ceil(16) as u64,
        0,
    ))
}
