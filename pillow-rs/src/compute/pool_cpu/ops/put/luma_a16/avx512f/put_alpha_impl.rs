//! AVX-512F PutAlpha adapter for native 16-bit luma-alpha samples.

use super::super::default::put_alpha_impl as scalar;
use crate::compute::pool_cpu::ops::put::helpers::put_alpha_avx512f;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: Kernel<'_>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    put_alpha_avx512f::replace_luma_alpha16(input.image, input.alpha, selection)
        .map(DynamicImage::ImageLumaA16)
}
