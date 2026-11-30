//! Existing masked native byte store compiled for `WasmSimd128`.

use super::super::super::helpers::put_pixel_vector;
use super::super::default::put_pixel_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    let color = input.write.color;
    put_pixel_vector::single_with_hidden_lanes::<crate::raster::LumaA<u8>, 2>(
        input,
        2,
        [color.1, color.2],
        [color.0, color.0],
        |pixel| [pixel.0[0], pixel.0[0]],
    )
    .map(DynamicImage::ImagePaletteAlpha8)
}
