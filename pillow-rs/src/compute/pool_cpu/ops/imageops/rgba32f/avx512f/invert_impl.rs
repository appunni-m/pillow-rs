use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

// NO_PILLOW_SUPPORT: direct Rust Invert supports this exact typed mode.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &super::super::ops::Input,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let output =
        crate::compute::pool_cpu::ops::imageops::helpers::avx512f_typed_invert::invert_f32(
            input,
            Mode::ImageRgba32F,
            16,
            selection,
        )?;
    Ok(DynamicImage::ImageRgba32F(output))
}
