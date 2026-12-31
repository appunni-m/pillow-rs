//! Existing native-byte prefix copy compiled for `WasmSimd128`.

use super::super::super::helpers::put_data_vector;
use super::super::default::put_data_impl as scalar;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(
    input: scalar::Kernel<'_>,
    _selection: crate::compute::registry::support::StrategySelection,
) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    put_data_vector::execute(input).map(DynamicImage::ImageF32)
}
