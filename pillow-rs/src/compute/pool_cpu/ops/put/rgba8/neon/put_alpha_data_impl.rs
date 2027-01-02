//! Original image-backed alpha implementation compiled for `Neon`.

use super::super::super::helpers::put_alpha_data_vector::NativeInput;
use super::super::super::helpers::put_alpha_neon;
use super::super::default::put_alpha_data_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = NativeInput<'a, crate::raster::Rgba<u8>>;

// VERIFY: source=reviewed@2027-01-02/neon-mask; parity=pass@native-arm64-putalpha-mask-boundaries; benchmark=fail@native-arm64-putalpha-mask-1024x768
#[inline]
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Result<Kernel<'_>, PilError> {
    NativeInput::new(input)
}

// VERIFY: source=reviewed@2027-01-02/neon-mask; parity=pass@native-arm64-putalpha-mask-boundaries; benchmark=fail@native-arm64-putalpha-mask-1024x768
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    put_alpha_neon::rgba_mask(input).map(DynamicImage::ImageRgba8)
}
