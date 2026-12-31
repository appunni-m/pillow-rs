//! AVX-512F PutAlphaData strategy for Pillow's premultiplied LA mode.

use super::super::default::put_alpha_data_impl as scalar;
use crate::compute::pool_cpu::ops::put::helpers::put_alpha_data_avx512f;
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Result<Kernel<'_>, PilError> {
    Ok(input)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: Kernel<'_>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    put_alpha_data_avx512f::la_premultiplied_replace_alpha(input, selection)
        .map(DynamicImage::ImageLumaA8)
}
