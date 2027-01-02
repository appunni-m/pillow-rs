//! Paste operation support and exact-mode strategy orchestration.
//!
//! Exact L-mask NEON subkernel guards are declared beside each byte mode's
//! architecture support; the same-mode generic vector strategy remains the
//! fallback for other requests. TODO(pillow-rs#3ptb): port the archived Rayon
//! clipping execution strategy to `pool_parallel` after CPU completion; keep
//! scheduling out of this serial backend. Cover all mode-by-architecture paths
//! and selection telemetry in CPU parity.
//! TODO(pillow-rs#61zk): assess a native AVX-512F widening path for masked
//! byte Paste only if it beats the current 128-bit route end to end; AVX-512F
//! has no byte/word arithmetic, and unmasked work is copy bandwidth limited.

use std::sync::Arc;

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    ModeSupport, OperationId, OperationInputs, OperationSupport, SecondaryInputFacts,
    StrategySelection, SupportAssessment,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

pub(crate) enum PreparedPaste<'a> {
    Aliased(super::helpers::aliased::Plan<'a>),
    One(super::one::ops::Strategy<'a>),
    ImageLuma8(super::luma8::ops::Strategy<'a>),
    ImageLumaA8(super::luma_a8::ops::Strategy<'a>),
    ImageLaPremultiplied8(super::la_premultiplied8::ops::Strategy<'a>),
    ImagePalette8(super::palette8::ops::Strategy<'a>),
    ImagePaletteAlpha8(super::palette_alpha8::ops::Strategy<'a>),
    ImageRgb8(super::rgb8::ops::Strategy<'a>),
    ImageRgba8(super::rgba8::ops::Strategy<'a>),
    ImageRgbPremultiplied8(super::rgb_premultiplied8::ops::Strategy<'a>),
    ImageRgbx8(super::rgbx8::ops::Strategy<'a>),
    ImageCmyk8(super::cmyk8::ops::Strategy<'a>),
    ImageYCbCr8(super::ycbcr8::ops::Strategy<'a>),
    ImageLab8(super::lab8::ops::Strategy<'a>),
    ImageHsv8(super::hsv8::ops::Strategy<'a>),
    ImageI32(super::i32::ops::Strategy<'a>),
    ImageF32(super::f32::ops::Strategy<'a>),
    ImageI16(super::i16::ops::Strategy<'a>),
    ImageI16L(super::i16l::ops::Strategy<'a>),
    ImageI16B(super::i16b::ops::Strategy<'a>),
    ImageI16N(super::i16n::ops::Strategy<'a>),
    ImageLumaA16(super::luma_a16::ops::Strategy<'a>),
    ImageRgb16(super::rgb16::ops::Strategy<'a>),
    ImageRgba16(super::rgba16::ops::Strategy<'a>),
    ImageRgb32F(super::rgb32f::ops::Strategy<'a>),
    ImageRgba32F(super::rgba32f::ops::Strategy<'a>),
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn classify_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::SUPPORT,
        Mode::ImageI32 => super::i32::ops::SUPPORT,
        Mode::ImageF32 => super::f32::ops::SUPPORT,
        Mode::ImageI16 => super::i16::ops::SUPPORT,
        Mode::ImageI16L => super::i16l::ops::SUPPORT,
        Mode::ImageI16B => super::i16b::ops::SUPPORT,
        Mode::ImageI16N => super::i16n::ops::SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::SUPPORT,
    }
}

/// Exhaustive Paste support, including core-only high-depth raster identities.
pub(crate) static SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Paste, &[], classify_mode);

impl PreparedPaste<'_> {
    // VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        match self {
            Self::Aliased(strategy) => &strategy.selection,
            Self::One(strategy) => &strategy.selection,
            Self::ImageLuma8(strategy) => &strategy.selection,
            Self::ImageLumaA8(strategy) => &strategy.selection,
            Self::ImageLaPremultiplied8(strategy) => &strategy.selection,
            Self::ImagePalette8(strategy) => &strategy.selection,
            Self::ImagePaletteAlpha8(strategy) => &strategy.selection,
            Self::ImageRgb8(strategy) => &strategy.selection,
            Self::ImageRgba8(strategy) => &strategy.selection,
            Self::ImageRgbPremultiplied8(strategy) => &strategy.selection,
            Self::ImageRgbx8(strategy) => &strategy.selection,
            Self::ImageCmyk8(strategy) => &strategy.selection,
            Self::ImageYCbCr8(strategy) => &strategy.selection,
            Self::ImageLab8(strategy) => &strategy.selection,
            Self::ImageHsv8(strategy) => &strategy.selection,
            Self::ImageI32(strategy) => &strategy.selection,
            Self::ImageF32(strategy) => &strategy.selection,
            Self::ImageI16(strategy) => &strategy.selection,
            Self::ImageI16L(strategy) => &strategy.selection,
            Self::ImageI16B(strategy) => &strategy.selection,
            Self::ImageI16N(strategy) => &strategy.selection,
            Self::ImageLumaA16(strategy) => &strategy.selection,
            Self::ImageRgb16(strategy) => &strategy.selection,
            Self::ImageRgba16(strategy) => &strategy.selection,
            Self::ImageRgb32F(strategy) => &strategy.selection,
            Self::ImageRgba32F(strategy) => &strategy.selection,
        }
    }

    // VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        match self {
            Self::Aliased(strategy) => strategy.execute(),
            Self::One(strategy) => super::one::ops::execute(strategy),
            Self::ImageLuma8(strategy) => super::luma8::ops::execute(strategy),
            Self::ImageLumaA8(strategy) => super::luma_a8::ops::execute(strategy),
            Self::ImageLaPremultiplied8(strategy) => {
                super::la_premultiplied8::ops::execute(strategy)
            }
            Self::ImagePalette8(strategy) => super::palette8::ops::execute(strategy),
            Self::ImagePaletteAlpha8(strategy) => super::palette_alpha8::ops::execute(strategy),
            Self::ImageRgb8(strategy) => super::rgb8::ops::execute(strategy),
            Self::ImageRgba8(strategy) => super::rgba8::ops::execute(strategy),
            Self::ImageRgbPremultiplied8(strategy) => {
                super::rgb_premultiplied8::ops::execute(strategy)
            }
            Self::ImageRgbx8(strategy) => super::rgbx8::ops::execute(strategy),
            Self::ImageCmyk8(strategy) => super::cmyk8::ops::execute(strategy),
            Self::ImageYCbCr8(strategy) => super::ycbcr8::ops::execute(strategy),
            Self::ImageLab8(strategy) => super::lab8::ops::execute(strategy),
            Self::ImageHsv8(strategy) => super::hsv8::ops::execute(strategy),
            Self::ImageI32(strategy) => super::i32::ops::execute(strategy),
            Self::ImageF32(strategy) => super::f32::ops::execute(strategy),
            Self::ImageI16(strategy) => super::i16::ops::execute(strategy),
            Self::ImageI16L(strategy) => super::i16l::ops::execute(strategy),
            Self::ImageI16B(strategy) => super::i16b::ops::execute(strategy),
            Self::ImageI16N(strategy) => super::i16n::ops::execute(strategy),
            Self::ImageLumaA16(strategy) => super::luma_a16::ops::execute(strategy),
            Self::ImageRgb16(strategy) => super::rgb16::ops::execute(strategy),
            Self::ImageRgba16(strategy) => super::rgba16::ops::execute(strategy),
            Self::ImageRgb32F(strategy) => super::rgb32f::ops::execute(strategy),
            Self::ImageRgba32F(strategy) => super::rgba32f::ops::execute(strategy),
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    context: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Paste {
        source,
        x,
        y,
        w,
        h,
        mask,
        mask_alpha,
        aliases,
    } = op
    else {
        return Err(PilError::ValueError("expected Paste op".into()));
    };
    let width =
        u32::try_from(*w).map_err(|_| PilError::ValueError("images do not match".into()))?;
    let height =
        u32::try_from(*h).map_err(|_| PilError::ValueError("images do not match".into()))?;
    let mut operand_receipts =
        crate::compute::PipelineOperationTelemetryCapture::begin_preserving_current();
    let source = source.materialized_shared_for_ops()?;
    operand_receipts.capture();
    let mask = mask
        .as_deref()
        .map(crate::image::Image::materialized_shared_for_ops)
        .transpose()?;
    operand_receipts.capture();
    operand_receipts.restore();
    let source_facts = secondary_facts(source.as_ref());
    let mask_facts = mask.as_deref().map(secondary_facts);
    let facts = input.facts().with_paste(
        source_facts,
        mask_facts,
        (i64::from(*x), i64::from(*y)),
        (width, height),
        *mask_alpha,
    );
    let mode_support = classify_mode(input.mode());
    // Live reads from the destination require the ordered scalar strategy.
    let live = aliases.any() && mask.is_some();
    let serial_context = live.then(|| {
        ExecutionContext::new(
            crate::compute::Backend::Cpu,
            crate::compute::Architecture::Default,
        )
    });
    let selection_context = serial_context.as_ref().unwrap_or(context);
    let mut selection = match mode_support.assess(selection_context, facts)? {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "Paste preparation received unresolved input facts".into(),
            ));
        }
    };
    if live {
        selection.requested_architecture = context.architecture();
        selection.fallback = (context.architecture() != crate::compute::Architecture::Default)
            .then_some(crate::compute::registry::support::FallbackReason::IneligibleRequest);
        let plan = super::helpers::aliased::Plan {
            destination: input.image,
            source,
            mask,
            mask_alpha: *mask_alpha,
            position: (i64::from(*x), i64::from(*y)),
            aliases: *aliases,
            selection,
        };
        return Ok(crate::compute::registry::PreparedOperation::from_paste(
            PreparedPaste::Aliased(plan),
        ));
    }
    let position = (i64::from(*x), i64::from(*y));
    let region_size = (width, height);
    let prepared = prepare_mode(
        input.image,
        Arc::clone(&source),
        mask,
        *mask_alpha,
        position,
        region_size,
        selection,
    )?;
    Ok(crate::compute::registry::PreparedOperation::from_paste(
        prepared,
    ))
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn prepare_mode<'a>(
    image: &'a DynamicImage,
    source: Arc<DynamicImage>,
    mask: Option<Arc<DynamicImage>>,
    mask_alpha: bool,
    position: (i64, i64),
    region_size: (u32, u32),
    selection: StrategySelection,
) -> Result<PreparedPaste<'a>, PilError> {
    macro_rules! prepare_mode_strategy {
        ($variant:ident, $module:ident, $image:ident) => {
            super::$module::ops::prepare(
                $image,
                source,
                mask,
                mask_alpha,
                position,
                region_size,
                selection,
            )
            .map(PreparedPaste::$variant)
        };
    }
    match image {
        DynamicImage::One(image) => prepare_mode_strategy!(One, one, image),
        DynamicImage::ImageLuma8(image) => prepare_mode_strategy!(ImageLuma8, luma8, image),
        DynamicImage::ImageLumaA8(image) => prepare_mode_strategy!(ImageLumaA8, luma_a8, image),
        DynamicImage::ImageLaPremultiplied8(image) => {
            prepare_mode_strategy!(ImageLaPremultiplied8, la_premultiplied8, image)
        }
        DynamicImage::ImagePalette8(image) => {
            prepare_mode_strategy!(ImagePalette8, palette8, image)
        }
        DynamicImage::ImagePaletteAlpha8(image) => {
            prepare_mode_strategy!(ImagePaletteAlpha8, palette_alpha8, image)
        }
        DynamicImage::ImageRgb8(image) => prepare_mode_strategy!(ImageRgb8, rgb8, image),
        DynamicImage::ImageRgba8(image) => prepare_mode_strategy!(ImageRgba8, rgba8, image),
        DynamicImage::ImageRgbPremultiplied8(image) => {
            prepare_mode_strategy!(ImageRgbPremultiplied8, rgb_premultiplied8, image)
        }
        DynamicImage::ImageRgbx8(image) => prepare_mode_strategy!(ImageRgbx8, rgbx8, image),
        DynamicImage::ImageCmyk8(image) => prepare_mode_strategy!(ImageCmyk8, cmyk8, image),
        DynamicImage::ImageYCbCr8(image) => prepare_mode_strategy!(ImageYCbCr8, ycbcr8, image),
        DynamicImage::ImageLab8(image) => prepare_mode_strategy!(ImageLab8, lab8, image),
        DynamicImage::ImageHsv8(image) => prepare_mode_strategy!(ImageHsv8, hsv8, image),
        DynamicImage::ImageI32(image) => prepare_mode_strategy!(ImageI32, i32, image),
        DynamicImage::ImageF32(image) => prepare_mode_strategy!(ImageF32, f32, image),
        DynamicImage::ImageI16(image) => prepare_mode_strategy!(ImageI16, i16, image),
        DynamicImage::ImageI16L(image) => prepare_mode_strategy!(ImageI16L, i16l, image),
        DynamicImage::ImageI16B(image) => prepare_mode_strategy!(ImageI16B, i16b, image),
        DynamicImage::ImageI16N(image) => prepare_mode_strategy!(ImageI16N, i16n, image),
        DynamicImage::ImageLumaA16(image) => {
            prepare_mode_strategy!(ImageLumaA16, luma_a16, image)
        }
        DynamicImage::ImageRgb16(image) => prepare_mode_strategy!(ImageRgb16, rgb16, image),
        DynamicImage::ImageRgba16(image) => prepare_mode_strategy!(ImageRgba16, rgba16, image),
        DynamicImage::ImageRgb32F(image) => prepare_mode_strategy!(ImageRgb32F, rgb32f, image),
        DynamicImage::ImageRgba32F(image) => prepare_mode_strategy!(ImageRgba32F, rgba32f, image),
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn secondary_facts(image: &DynamicImage) -> SecondaryInputFacts {
    SecondaryInputFacts {
        mode: image.mode(),
        width: image.width(),
        height: image.height(),
        byte_len: Some(image.as_bytes().len()),
    }
}
