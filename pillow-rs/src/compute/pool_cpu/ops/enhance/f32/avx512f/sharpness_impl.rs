//! AVX-512F ImageF32 Sharpness binding.

// NO_PILLOW_SUPPORT: native ImageF32 Sharpness extends Pillow's mode contract.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::RgbaImage,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<crate::raster::RgbaImage, crate::error::PilError> {
    super::super::super::helpers::sharpness_avx512f::f32_carrier::execute(source, factor, selection)
}
