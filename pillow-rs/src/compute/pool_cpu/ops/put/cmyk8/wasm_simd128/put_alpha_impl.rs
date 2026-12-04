//! Original constant-alpha vector implementation compiled for `WasmSimd128`.

use super::super::super::helpers::put_alpha_vector;
use super::super::default::put_alpha_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

#[inline]
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    input
}

#[inline]
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    put_alpha_vector::native_constant::<4, 4, true, _, _>(input).map(DynamicImage::ImageRgba8)
}
