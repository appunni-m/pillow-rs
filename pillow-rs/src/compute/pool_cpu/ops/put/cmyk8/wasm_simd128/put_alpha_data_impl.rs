//! Original image-backed alpha implementation compiled for `WasmSimd128`.

use super::super::super::helpers::put_alpha_data_vector::{self, NativeInput};
use super::super::default::put_alpha_data_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = NativeInput<'a, crate::raster::Rgba<u8>>;

#[inline]
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Result<Kernel<'_>, PilError> {
    NativeInput::new(input)
}

#[inline]
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    put_alpha_data_vector::native_mask::<4, 4, true, _, _>(input).map(DynamicImage::ImageRgba8)
}
