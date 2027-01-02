//! Prepared execution boundary for Merge.

use std::sync::Arc;

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    ImplementationSupport, OperationInputs, StrategySelection,
};
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn architectures(mode: Mode) -> &'static [ImplementationSupport] {
    use crate::compute::pool_cpu::ops::composite::ops::{
        MERGE_CMYK_ARCHITECTURES, MERGE_LA_ARCHITECTURES, MERGE_RGB_ARCHITECTURES,
        MERGE_RGBA_ARCHITECTURES,
    };

    match mode {
        Mode::ImageLumaA8 => &MERGE_LA_ARCHITECTURES,
        Mode::ImageRgb8 => MERGE_RGB_ARCHITECTURES,
        Mode::ImageRgba8 => &MERGE_RGBA_ARCHITECTURES,
        Mode::ImageCmyk8 => &MERGE_CMYK_ARCHITECTURES,
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => &[],
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) struct PreparedMerge<'a> {
    source: &'a DynamicImage,
    remaining: Vec<Arc<DynamicImage>>,
    mode: Mode,
    selection: StrategySelection,
}

impl PreparedMerge<'_> {
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        super::super::super::ops::execute_merge_mode(
            self.mode,
            self.source,
            &self.remaining,
            &self.selection,
        )
    }
}

// VERIFY: source=reviewed@2027-01-02/merge-eager-boundary; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn prepare_merge<'a>(
    input: OperationInputs<'a>,
    target: Mode,
    bands: &'a [Image],
    ctx: &ExecutionContext,
) -> Result<PreparedMerge<'a>, PilError> {
    let selection = super::super::super::ops::select_merge(
        target,
        super::super::super::ops::merge_facts(input, target, bands)?,
        ctx,
    )?;
    let mut remaining = crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity(
        bands.len().saturating_sub(1),
    )?;
    for band in bands.iter().skip(1) {
        remaining.push(band.materialized_shared()?);
    }
    Ok(PreparedMerge {
        source: input.image,
        remaining,
        mode: target,
        selection,
    })
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare_merge_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Merge { mode, bands } = op else {
        return Err(PilError::ValueError("expected Merge op".into()));
    };
    prepare_merge(input, *mode, bands, ctx)
        .map(crate::compute::registry::PreparedOperation::from_merge)
}
