//! AVX-512F PutData strategy for rgb premultiplied8 mode.

use super::super::default::put_data_impl as scalar;
use crate::compute::pool_cpu::ops::put::helpers::put_data_avx512f;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) struct Kernel<'a> {
    input: scalar::Kernel<'a>,
    selection: StrategySelection,
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(input: scalar::Kernel<'_>, selection: StrategySelection) -> Kernel<'_> {
    Kernel { input, selection }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    put_data_avx512f::execute(input.input, &input.selection)
        .map(DynamicImage::ImageRgbPremultiplied8)
}
