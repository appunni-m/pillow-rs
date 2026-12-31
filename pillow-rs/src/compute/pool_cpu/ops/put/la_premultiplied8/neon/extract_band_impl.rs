//! Native-band extraction adapter for premultiplied LA samples.

use super::super::super::helpers::extract_band_vector as vector;
use super::super::default::extract_band_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = vector::NeonBand<'a, crate::raster::LumaA<u8>>;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    vector::prepare_neon(input)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    vector::neon::<crate::raster::LumaA<u8>, 2>(input)
}
