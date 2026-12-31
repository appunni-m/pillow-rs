//! Original serial ExtractBand algorithm for `ImageI16B`.

use super::super::super::helpers::extract_band::{self as helpers, CheckedBand};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::Luma<u16>, Vec<u16>>;
pub(crate) type Kernel<'a> = CheckedBand<'a, crate::raster::Luma<u16>>;

#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input, index: u8) -> Result<Kernel<'_>, PilError> {
    CheckedBand::new(input, index)
}

#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    helpers::clipped_luma16(input)
}
