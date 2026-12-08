//! Process native unsigned-16 luma samples with Pillow's established clipping.

use super::super::super::helpers::luma::{Checked, native_luma16_clipped};
use crate::error::PilError;
use crate::raster::{GrayImage, ImageBuffer, Luma};

pub(crate) type Input = ImageBuffer<Luma<u16>, Vec<u16>>;
pub(crate) type Kernel<'a> = Checked<'a, Luma<u16>>;

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Result<Kernel<'_>, PilError> {
    Checked::new(input)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    native_luma16_clipped(
        input.input.as_raw(),
        input.input.width(),
        input.input.height(),
        input.dimensions,
    )
}
