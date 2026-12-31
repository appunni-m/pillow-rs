//! AVX-512F ImageI16B Sharpness binding.

// NO_PILLOW_SUPPORT: native ImageI16B Sharpness extends Pillow's mode contract.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::ImageBuffer<crate::raster::Luma<u16>, Vec<u16>>,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<crate::raster::ImageBuffer<crate::raster::Luma<u16>, Vec<u16>>, crate::error::PilError>
{
    super::super::super::helpers::sharpness_avx512f::u16_samples::execute_image::<_, 1, 1>(
        source, factor, selection,
    )
}
