//! Original scalar sample conversion for one.

use super::super::super::helpers::luma::finish;
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::GrayImage;

pub(crate) type Input = GrayImage;
pub(crate) type Kernel<'a> = &'a Input;

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Kernel<'_> {
    input
}
// VERIFY: source=reviewed@2026-12-15; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(input.width(), input.height(), 1)?;
    let source = &input.as_raw()[..dimensions.total_pixels()];
    let mut bytes = try_buffer_with_capacity(source.len())?;
    bytes.extend_from_slice(source);
    let mut gray = finish(input.width(), input.height(), bytes)?;
    for pixel in gray.pixels_mut() {
        pixel[0] = if pixel[0] == 0 { 0 } else { u8::MAX };
    }
    Ok(gray)
}
