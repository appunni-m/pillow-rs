//! AlphaComposite support and prepared mode strategies.

use std::sync::Arc;

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    ModeSupport, OperationId, OperationInputs, OperationSupport, RejectionKind, StrategySelection,
    SupportAssessment,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

pub(crate) enum PreparedAlphaComposite<'a> {
    ImageLumaA8(super::super::super::luma_a8::ops::Strategy<'a>),
    ImageRgba8(super::super::super::rgba8::ops::Strategy<'a>),
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn classify_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::ImageLumaA8 => super::super::super::luma_a8::ops::SUPPORT,
        Mode::ImageRgba8 => super::super::super::rgba8::ops::SUPPORT,
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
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
        | Mode::ImageRgba32F => ModeSupport::Rejected {
            mode,
            reason: "image has wrong mode",
            kind: RejectionKind::ValueError,
        },
    }
}

/// Complete support contract for Pillow's LA and RGBA AlphaComposite modes.
// TODO(pillow-rs#3ptb): verify LA/RGBA pixels, im1-then-im2 load faults before
// mode/size admission, eager static output, and instance-route receipts.
pub(crate) static ALPHA_COMPOSITE_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::AlphaComposite, &[], classify_mode);

impl PreparedAlphaComposite<'_> {
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        match self {
            Self::ImageLumaA8(strategy) => strategy.selection(),
            Self::ImageRgba8(strategy) => strategy.selection(),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        match self {
            Self::ImageLumaA8(strategy) => strategy.execute(),
            Self::ImageRgba8(strategy) => strategy.execute(),
        }
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn assess_with_mode(
    inputs: OperationInputs<'_>,
    mode: Mode,
    source: crate::compute::registry::support::SecondaryInputFacts,
    destination_offset: (i32, i32),
    source_offset: (i32, i32),
    ctx: &ExecutionContext,
) -> Result<SupportAssessment, PilError> {
    let facts = inputs
        .facts()
        .with_alpha_composite(source, destination_offset, source_offset);
    classify_mode(mode).assess(ctx, facts)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: OperationInputs<'a>,
    source: Arc<DynamicImage>,
    destination_offset: (i32, i32),
    source_offset: (i32, i32),
    ctx: &ExecutionContext,
) -> Result<PreparedAlphaComposite<'a>, PilError> {
    let mode = input.mode();
    prepare_with_mode(input, mode, source, destination_offset, source_offset, ctx)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn prepare_with_mode<'a>(
    input: OperationInputs<'a>,
    mode: Mode,
    source: Arc<DynamicImage>,
    destination_offset: (i32, i32),
    source_offset: (i32, i32),
    ctx: &ExecutionContext,
) -> Result<PreparedAlphaComposite<'a>, PilError> {
    let secondary = crate::compute::registry::support::SecondaryInputFacts {
        mode: source.mode(),
        width: source.width(),
        height: source.height(),
        byte_len: Some(source.as_bytes().len()),
    };
    let selection = match assess_with_mode(
        input,
        mode,
        secondary,
        destination_offset,
        source_offset,
        ctx,
    )? {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "AlphaComposite preparation received unresolved image facts".into(),
            ));
        }
    };

    match input.image {
        DynamicImage::ImageLumaA8(destination) => Ok(PreparedAlphaComposite::ImageLumaA8(
            super::super::super::luma_a8::ops::prepare(destination, source, selection)?,
        )),
        DynamicImage::ImageRgba8(destination) => Ok(PreparedAlphaComposite::ImageRgba8(
            super::super::super::rgba8::ops::prepare(destination, source, selection)?,
        )),
        DynamicImage::One(_)
        | DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageLaPremultiplied8(_)
        | DynamicImage::ImagePalette8(_)
        | DynamicImage::ImagePaletteAlpha8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgbPremultiplied8(_)
        | DynamicImage::ImageRgbx8(_)
        | DynamicImage::ImageCmyk8(_)
        | DynamicImage::ImageYCbCr8(_)
        | DynamicImage::ImageLab8(_)
        | DynamicImage::ImageHsv8(_)
        | DynamicImage::ImageI32(_)
        | DynamicImage::ImageF32(_)
        | DynamicImage::ImageI16(_)
        | DynamicImage::ImageI16L(_)
        | DynamicImage::ImageI16B(_)
        | DynamicImage::ImageI16N(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_)
        | DynamicImage::ImageRgb32F(_)
        | DynamicImage::ImageRgba32F(_) => Err(PilError::InternalError(
            "AlphaComposite support and mode routing disagree".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::AlphaComposite { source, dest, src } = op else {
        return Err(PilError::ValueError("expected AlphaComposite op".into()));
    };
    let mode = input.mode();
    if let ModeSupport::Rejected { reason, kind, .. } = classify_mode(mode) {
        return Err(kind.into_error(reason));
    }
    let source = source.materialized_shared()?;
    prepare_with_mode(input, mode, source, *dest, *src, ctx)
        .map(crate::compute::registry::PreparedOperation::from_alpha_composite)
}
