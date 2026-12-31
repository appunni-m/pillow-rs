//! AVX-512F ImageRgb16 Sharpness binding.

// NO_PILLOW_SUPPORT: native ImageRgb16 Sharpness extends Pillow's mode contract.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::ImageBuffer<crate::raster::Rgb<u16>, Vec<u16>>,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<crate::raster::ImageBuffer<crate::raster::Rgb<u16>, Vec<u16>>, crate::error::PilError> {
    super::super::super::helpers::sharpness_avx512f::u16_samples::execute_image::<_, 3, 3>(
        source, factor, selection,
    )
}
