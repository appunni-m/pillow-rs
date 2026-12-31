use super::layout::{DrawLayout, layout_for_mode};
use crate::compute::Architecture;
use crate::compute::registry::support::StrategySelection;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn is_eligible(
    image: &crate::raster::DynamicImage,
    ops: &[crate::pipeline::PipelineOp],
    mode: crate::raster::Mode,
    architecture: Architecture,
) -> bool {
    if image.mode() != mode || ops.is_empty() {
        return false;
    }
    let Some(layout) = layout_for_mode(mode) else {
        return false;
    };
    if !super::admission::has_vectorized_byte_rows(image, layout.channels, architecture)
        || (architecture == Architecture::Avx512F
            && ops.iter().any(super::admission::uses_rgb_alpha_blend))
    {
        return false;
    }
    ops.iter()
        .all(|op| super::admission::supports_for_image(image, op, layout, architecture))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute<const CHANNELS: usize>(
    image: &crate::raster::DynamicImage,
    ops: &[crate::pipeline::PipelineOp],
    mode: crate::raster::Mode,
) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
    let layout = DrawLayout::new(mode, CHANNELS);
    if image.mode() != mode || layout_for_mode(mode) != Some(layout) {
        return Err(crate::error::PilError::InternalError(
            "Draw architecture strategy does not match the exact mode".into(),
        ));
    }
    super::execute::execute::<16>(image, ops, layout)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn avx512f_execute(
    image: &crate::raster::DynamicImage,
    ops: &[crate::pipeline::PipelineOp],
    mode: crate::raster::Mode,
    selection: &StrategySelection,
) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
    if !is_eligible(image, ops, mode, Architecture::Avx512F) {
        return Err(crate::error::PilError::InternalError(
            "Draw AVX-512F strategy received ineligible operation inputs".into(),
        ));
    }
    let layout = layout_for_mode(mode).ok_or_else(|| {
        crate::error::PilError::InternalError(
            "Draw AVX-512F strategy received an unsupported raster mode".into(),
        )
    })?;
    let layout = layout.select_avx512f(selection)?;
    let output = super::execute::execute::<64>(image, ops, layout)?;
    crate::compute::record_pipeline_operation_path("avx512f");
    Ok(output)
}
