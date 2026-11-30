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
    put_pixel_vector::single::<crate::raster::Rgba<u8>, 4>(input).map(DynamicImage::ImageRgba8)
}

pub(crate) type BatchKernel<'a> = scalar::BatchKernel<'a>;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare_batch(input: scalar::BatchKernel<'_>) -> BatchKernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute_batch(
    input: BatchKernel<'_>,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    put_pixel_vector::batch(input, selection).map(DynamicImage::ImageRgba8)
}
