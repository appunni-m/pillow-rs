//! Original constant-alpha vector implementation compiled for `WasmSimd128`.

use super::super::super::helpers::put_alpha_vector;
use super::super::default::put_alpha_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    put_alpha_vector::native_constant::<1, 2, false, _, _>(input)
        .map(DynamicImage::ImagePaletteAlpha8)
}
