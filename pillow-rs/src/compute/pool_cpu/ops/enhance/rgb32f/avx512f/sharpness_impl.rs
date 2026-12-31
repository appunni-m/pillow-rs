//! AVX-512F ImageRgb32F Sharpness binding.

// NO_PILLOW_SUPPORT: native ImageRgb32F Sharpness extends Pillow's mode contract.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::Rgb32FImage,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<crate::raster::Rgb32FImage, crate::error::PilError> {
    super::super::super::helpers::sharpness_avx512f::f32_samples::execute_image::<_, 3, 3>(
        source, factor, selection,
    )
}
