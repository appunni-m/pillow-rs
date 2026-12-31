//! AVX-512F constant-alpha strategy for Pillow's premultiplied RGBA mode.

use super::super::default::put_alpha_impl as scalar;
use crate::compute::pool_cpu::ops::put::helpers::put_alpha_avx512f;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn prepare(input: Kernel<'_>) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: Kernel<'_>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, crate::error::PilError> {
    put_alpha_avx512f::unpremultiply_rgba(input.image, input.alpha, selection)
        .map(DynamicImage::ImageRgba8)
}
