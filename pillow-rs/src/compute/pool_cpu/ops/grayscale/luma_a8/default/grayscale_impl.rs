//! Archived serial grayscale loop for the exact luma_a8 identity.

use super::super::super::helpers::luma::{Checked, finish};
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, GrayImage, LumaA};

pub(crate) type Input = GrayAlphaImage;
pub(crate) type Kernel<'a> = Checked<'a, LumaA<u8>>;

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Result<Kernel<'_>, PilError> {
    Checked::new(input)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    let source = input.input.as_raw();
    let mut bytes = try_buffer_with_capacity(source.len() / 2)?;
    bytes.extend(source.chunks_exact(2).map(|pixel| pixel[0]));
    finish(input.input.width(), input.input.height(), bytes)
}
