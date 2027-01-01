//! Filter support contracts and prepared CPU dispatch.
//!
//! TODO(pillow-rs#3ptb): run the added ModeFilter mode, P index/palette, and
//! L info-map parity cases; add backend-fallback receipts and target-only
//! output/selection coverage for all fourteen Pillow-supported byte modes.
//! Include the RGBA radius-seven small-shape
//! architecture fallback; cover the exact-binomial I32 AVX/FMA route and ineligible-request
//! Default fallback; freeze non-finite/out-of-i32-range I16 and non-finite I32
//! kernel cast behavior; add parity cases for UnsharpMask(P), GaussianBlur(PA),
//! non-rank F32 rejection, Kernel mode-before-parameter
//! errors, and include Python load, public filter-protocol, and mode-preflight
//! outcomes in CPU parity. Pillow loads before constructing/checking the filter,
//! then calls `.filter` directly or splits custom non-multiband filters by band.
//! Include a compactly generated direct-Rust image wider than `i32::MAX` for the
//! Default byte and I32 Filter3x3/Filter5x5 paths; their row index boundary was
//! widened to `usize` after source review.
//! Freeze size-3-or-larger rank-filter empty-image behavior
//! as a safe empty result; Pillow 12.2 reaches an edge read in `ImagingExpand`.
//! Compact mode lanes follow Pillow's physical-byte rules: Filter.c copies the
//! border and zeros omitted lanes in its interior, deriving canonical input
//! lanes when no sidecar exists; BoxBlur filters all four bytes, and
//! UnsharpMask applies the same blend to the filtered lanes. Native rank and
//! ModeFilter kernels process omitted bytes independently.
//! TODO(pillow-rs#3ptb): freeze these physical-lane cases in CPU parity.
//! Filter3x3/Filter5x5, blur, extrema, and rank mode/architecture paths and
//! direct/eager callers have source crosswalks in the CPU inventory.
//! TODO(pillow-rs#3ptb): verify public filter callback/fault behavior and composed
//! GaussianBlur selection receipts in CPU parity.
//! Keep Rayon out of this serial owner.
//!
//! NO_PILLOW_SUPPORT: rank filters keep zero-sized rasters empty for windows
//! of size three or larger; Pillow 12.2's expansion path reaches an edge read.

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OperationInputs,
    OperationSupport, OutputModeRule, PaletteInput, RejectionKind, StrategyInputs,
    StrategySelection, SupportAssessment,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

const NO_INPUTS: &[crate::compute::registry::support::InputContract] = &[];
const FILTER3X3_INPUTS: &[InputContract] = &[InputContract::Filter3x3Parameters];
const FILTER5X5_INPUTS: &[InputContract] = &[InputContract::Filter5x5Parameters];
const GAUSSIAN_BLUR_INPUTS: &[InputContract] = &[InputContract::GaussianBlurSigma];
const BOX_BLUR_INPUTS: &[InputContract] = &[InputContract::BoxBlurParameters];
const BOX_BLUR_XY_INPUTS: &[InputContract] = &[InputContract::BoxBlurXYParameters];
pub(super) const UNSHARP_INPUTS: &[InputContract] = &[InputContract::UnsharpMaskParameters];
pub(super) const PALETTE_MODE: &str = "cannot filter palette images";
pub(super) const INTERNAL_MODE: &str = "CPU filter does not support this internal raster mode";
pub(super) const WRONG_UNSHARP_MODE: &str = "image has wrong mode";
const RANK_WINDOW: &[InputContract] = &[InputContract::OddRankWindow {
    rank_required: false,
}];
const RANK_WINDOW_VALUE: &[InputContract] = &[InputContract::OddRankWindow {
    rank_required: true,
}];
const MODE_FILTER_INPUTS: &[InputContract] = &[InputContract::ModeFilterWindow];

/// Select the archived three-pass Default blur fusion only for its exact modes.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) const fn default_blur_uses_three_pass_fusion(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::ImageLuma8 | Mode::ImageLumaA8 | Mode::ImageRgb8 | Mode::ImageRgba8
    )
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) const fn inputs_for(operation: OperationId) -> &'static [InputContract] {
    match operation {
        OperationId::Filter3x3 => FILTER3X3_INPUTS,
        OperationId::Filter5x5 => FILTER5X5_INPUTS,
        OperationId::GaussianBlur => GAUSSIAN_BLUR_INPUTS,
        OperationId::BoxBlur => BOX_BLUR_INPUTS,
        OperationId::BoxBlurXY => BOX_BLUR_XY_INPUTS,
        OperationId::UnsharpMask => UNSHARP_INPUTS,
        OperationId::MedianFilter | OperationId::MaxFilter | OperationId::MinFilter => RANK_WINDOW,
        OperationId::RankFilter | OperationId::ImagingCorePaletteRankFilter => RANK_WINDOW_VALUE,
        OperationId::ModeFilter => MODE_FILTER_INPUTS,
        _ => NO_INPUTS,
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn core_only_reason(operation: OperationId) -> &'static str {
    match operation {
        OperationId::GaussianBlur | OperationId::BoxBlur | OperationId::BoxBlurXY => {
            "native per-mode blur extends Pillow's supported uint8 mode set"
        }
        OperationId::MedianFilter
        | OperationId::MaxFilter
        | OperationId::MinFilter
        | OperationId::RankFilter => {
            "native per-channel rank filtering extends Pillow's scalar mode contract"
        }
        _ => "native filter mode extension",
    }
}

// NO_PILLOW_SUPPORT: callers use this helper only for native mode extensions
// whose Pillow mode contract is narrower; `core_only_reason` records the case.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) fn core_only(
    operation: OperationId,
    mode: Mode,
    architectures: &'static [ImplementationSupport],
) -> ModeSupport {
    ModeSupport::cpu_core_only(
        operation,
        mode,
        OutputModeRule::Preserve,
        inputs_for(operation),
        architectures,
        core_only_reason(operation),
    )
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) fn core_only_serial(operation: OperationId, mode: Mode) -> ModeSupport {
    core_only(operation, mode, &[])
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) fn serial_mode_filter(mode: Mode) -> ModeSupport {
    ModeSupport::serial(OperationId::ModeFilter, mode, MODE_FILTER_INPUTS)
}

/// Declares a native Filter3x3 or Filter5x5 strategy implemented by Pillow.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) fn pillow_kernel(
    operation: OperationId,
    mode: Mode,
    architectures: &'static [ImplementationSupport],
) -> ModeSupport {
    ModeSupport::cpu(
        operation,
        mode,
        OutputModeRule::Preserve,
        inputs_for(operation),
        architectures,
    )
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(super) fn rejected(mode: Mode, reason: &'static str) -> ModeSupport {
    ModeSupport::Rejected {
        mode,
        reason,
        kind: RejectionKind::ValueError,
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn support_for_mode(operation: OperationId, mode: Mode) -> ModeSupport {
    FilterModeStrategy::for_mode(mode).support(operation)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn mode_filter_support_for_mode(mode: Mode) -> ModeSupport {
    FilterModeStrategy::for_mode(mode).mode_filter_support()
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn unsharp_support_for_mode(mode: Mode) -> ModeSupport {
    FilterModeStrategy::for_mode(mode).unsharp_support()
}

pub(crate) static FILTER3X3_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Filter3x3, FILTER3X3_INPUTS, |mode| {
        support_for_mode(OperationId::Filter3x3, mode)
    });
pub(crate) static FILTER5X5_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Filter5x5, FILTER5X5_INPUTS, |mode| {
        support_for_mode(OperationId::Filter5x5, mode)
    });
pub(crate) static GAUSSIAN_BLUR_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::GaussianBlur, GAUSSIAN_BLUR_INPUTS, |mode| {
        support_for_mode(OperationId::GaussianBlur, mode)
    });
pub(crate) static BOX_BLUR_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::BoxBlur, BOX_BLUR_INPUTS, |mode| {
        support_for_mode(OperationId::BoxBlur, mode)
    });
pub(crate) static BOX_BLUR_XY_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::BoxBlurXY, BOX_BLUR_XY_INPUTS, |mode| {
        support_for_mode(OperationId::BoxBlurXY, mode)
    });
pub(crate) static UNSHARP_MASK_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::UnsharpMask,
    UNSHARP_INPUTS,
    unsharp_support_for_mode,
);
pub(crate) static MEDIAN_FILTER_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::MedianFilter, RANK_WINDOW, |mode| {
        support_for_mode(OperationId::MedianFilter, mode)
    });
pub(crate) static MAX_FILTER_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::MaxFilter, RANK_WINDOW, |mode| {
        support_for_mode(OperationId::MaxFilter, mode)
    });
pub(crate) static MIN_FILTER_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::MinFilter, RANK_WINDOW, |mode| {
        support_for_mode(OperationId::MinFilter, mode)
    });
pub(crate) static RANK_FILTER_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::RankFilter, RANK_WINDOW_VALUE, |mode| {
        support_for_mode(OperationId::RankFilter, mode)
    });
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) static IMAGING_CORE_PALETTE_RANK_FILTER_SUPPORT: OperationSupport =
    OperationSupport::new(
        OperationId::ImagingCorePaletteRankFilter,
        RANK_WINDOW_VALUE,
        |mode| {
            FilterModeStrategy::for_mode(mode).support(OperationId::ImagingCorePaletteRankFilter)
        },
    );
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) static MODE_FILTER_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::ModeFilter,
    MODE_FILTER_INPUTS,
    mode_filter_support_for_mode,
);

/// Prepared mode and architecture selection for the direct UnsharpMask blend.
struct PreparedUnsharpBlend {
    strategy: FilterModeStrategy,
    percent: i32,
    threshold: i32,
    selection: StrategySelection,
}

impl PreparedUnsharpBlend {
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    /// Applies the selected implementation to the original and blur buffers.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn execute(self, original: &[u8], blurred_output: &mut [u8]) -> Result<(), PilError> {
        self.strategy.execute_unsharp_blend(
            &self.selection,
            original,
            blurred_output,
            self.percent,
            self.threshold,
        )
    }
}

/// Prepared UnsharpMask composition with the Gaussian blur dependency selected
/// from the same injected context as the native-mode blend.
pub(crate) struct PreparedUnsharpMask<'a> {
    original: &'a DynamicImage,
    blur: crate::compute::registry::PreparedOperation<'a>,
    blend: PreparedUnsharpBlend,
}

impl PreparedUnsharpMask<'_> {
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        self.blend.selection()
    }

    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let Self {
            original,
            blur,
            blend,
        } = self;
        let percent = blend.percent;
        let threshold = blend.threshold;
        let mut blurred = blur.execute()?;
        // Mutable byte access invalidates mode-blind hidden lanes. GaussianBlur
        // already produced the Pillow padding lanes, so restore them after
        // blending the compact logical carrier and before blending those lanes.
        let blurred_lanes = blurred.take_hidden_pixel_lanes();
        {
            let Some(blurred_bytes) = blurred.as_bytes_mut() else {
                return Err(PilError::InternalError(
                    "UnsharpMask Gaussian blur has no mutable native byte storage".into(),
                ));
            };
            blend.execute(original.as_bytes(), blurred_bytes)?;
        }
        if !blurred.replace_hidden_pixel_lanes(blurred_lanes) {
            return Err(PilError::InternalError(
                "UnsharpMask Gaussian blur could not restore its Pillow physical lanes".into(),
            ));
        }
        super::helpers::hidden_lanes::finish_unsharp(original, &mut blurred, percent, threshold)?;
        Ok(blurred)
    }
}

/// Prepared direct ModeFilter with its exact mode contract and serial selection.
pub(crate) struct PreparedModeFilter<'a> {
    image: &'a DynamicImage,
    strategy: FilterModeStrategy,
    size: u32,
    selection: StrategySelection,
}

impl PreparedModeFilter<'_> {
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let mut output = self.strategy.execute_mode_filter(self.image, self.size)?;
        super::helpers::hidden_lanes::finish_mode_filter(self.image, &mut output, self.size)?;
        Ok(output)
    }
}

/// Selects the direct ModeFilter mode strategy before applying its native-byte helper.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare_mode_filter<'a>(
    image: &'a DynamicImage,
    size: u32,
    context: &ExecutionContext,
) -> Result<PreparedModeFilter<'a>, PilError> {
    let inputs = OperationInputs {
        image,
        palette: PaletteInput::default(),
    };
    let mode = inputs.mode();
    let strategy = FilterModeStrategy::for_mode(mode);
    let support = MODE_FILTER_SUPPORT.for_mode(mode);
    let facts = inputs.facts().with_filter_window(size, None);
    let selection = match support.assess(context, facts)? {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "materialized ModeFilter has unresolved strategy facts".into(),
            ));
        }
    };
    Ok(PreparedModeFilter {
        image,
        strategy,
        size,
        selection,
    })
}

/// Select the direct UnsharpMask blend from its declared exact-mode strategy.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn prepare_unsharp_blend(
    image: &DynamicImage,
    sigma: f32,
    percent: i32,
    threshold: i32,
    ctx: &ExecutionContext,
) -> Result<PreparedUnsharpBlend, PilError> {
    let inputs = OperationInputs {
        image,
        palette: PaletteInput::default(),
    };
    let strategy = FilterModeStrategy::for_mode(inputs.mode());
    let mode = strategy.mode();
    let facts = inputs.facts().with_unsharp_mask(sigma, percent, threshold);
    let selection = match UNSHARP_MASK_SUPPORT.for_mode(mode).assess(ctx, facts)? {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "materialized UnsharpMask has unresolved strategy facts".into(),
            ));
        }
    };
    Ok(PreparedUnsharpBlend {
        strategy,
        percent,
        threshold,
        selection,
    })
}

/// Selects and composes the mode-specific blend with its GaussianBlur input.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn prepare_unsharp_mask<'a>(
    image: &'a DynamicImage,
    sigma: f32,
    percent: i32,
    threshold: i32,
    ctx: &ExecutionContext,
) -> Result<PreparedUnsharpMask<'a>, PilError> {
    let blend = prepare_unsharp_blend(image, sigma, percent, threshold, ctx)?;
    let blur_op = PipelineOp::GaussianBlur { sigma };
    let blur_inputs = OperationInputs {
        image,
        palette: PaletteInput::default(),
    };
    let blur = prepare_pipeline(blur_inputs, &blur_op, ctx)?;
    Ok(PreparedUnsharpMask {
        original: image,
        blur,
        blend,
    })
}

#[derive(Clone, Copy)]
pub(crate) enum FilterRequest {
    Filter3x3 {
        kernel: [f32; 9],
        scale: f32,
        offset: f32,
    },
    Filter5x5 {
        kernel: [f32; 25],
        scale: f32,
        offset: f32,
    },
    GaussianBlur {
        sigma: f32,
    },
    BoxBlur {
        radius: u32,
    },
    BoxBlurXY {
        radius_x: f32,
        radius_y: f32,
        passes: u32,
    },
    MedianFilter {
        size: u32,
    },
    MaxFilter {
        size: u32,
    },
    MinFilter {
        size: u32,
    },
    RankFilter {
        size: u32,
        rank: u32,
    },
}

impl FilterRequest {
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    fn operation(self) -> OperationId {
        match self {
            Self::Filter3x3 { .. } => OperationId::Filter3x3,
            Self::Filter5x5 { .. } => OperationId::Filter5x5,
            Self::GaussianBlur { .. } => OperationId::GaussianBlur,
            Self::BoxBlur { .. } => OperationId::BoxBlur,
            Self::BoxBlurXY { .. } => OperationId::BoxBlurXY,
            Self::MedianFilter { .. } => OperationId::MedianFilter,
            Self::MaxFilter { .. } => OperationId::MaxFilter,
            Self::MinFilter { .. } => OperationId::MinFilter,
            Self::RankFilter { .. } => OperationId::RankFilter,
        }
    }
}

/// Prepared native-mode filter with a concrete CPU architecture selection.
pub(crate) struct PreparedFilter<'a> {
    image: &'a DynamicImage,
    strategy: FilterModeStrategy,
    request: FilterRequest,
    selection: StrategySelection,
    context: ExecutionContext,
}

impl PreparedFilter<'_> {
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn shared_identity_proof(&self) -> Option<bool> {
        let FilterRequest::Filter3x3 {
            kernel,
            scale,
            offset,
        } = self.request
        else {
            return None;
        };
        (self.strategy.mode() == Mode::ImageI32).then(|| {
            super::i32::ops::prepared_uniform_filter3x3_identity(
                self.image,
                &kernel,
                scale,
                offset,
                &self.selection,
            )
        })
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let image = self.image;
        let request = self.request;
        let selection = &self.selection;
        let context = self.context;
        let output = if selection.implementation.architecture
            != crate::compute::Architecture::Default
            && matches!(
                request,
                FilterRequest::GaussianBlur { .. }
                    | FilterRequest::BoxBlur { .. }
                    | FilterRequest::BoxBlurXY { .. }
            ) {
            self.strategy
                .execute_architecture_blur(image, request, selection, &context)
        } else {
            self.strategy.execute(image, request, selection, &context)
        }?;
        let mut output = output;
        super::helpers::hidden_lanes::finish(image, &mut output, request)?;
        Ok(output)
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn request(op: &PipelineOp) -> Result<FilterRequest, PilError> {
    match op {
        PipelineOp::Filter3x3 {
            kernel,
            scale,
            offset,
        } => Ok(FilterRequest::Filter3x3 {
            kernel: *kernel,
            scale: *scale,
            offset: *offset,
        }),
        PipelineOp::Filter5x5 {
            kernel,
            scale,
            offset,
        } => Ok(FilterRequest::Filter5x5 {
            kernel: *kernel,
            scale: *scale,
            offset: *offset,
        }),
        PipelineOp::GaussianBlur { sigma } => Ok(FilterRequest::GaussianBlur { sigma: *sigma }),
        PipelineOp::BoxBlur { radius } => Ok(FilterRequest::BoxBlur { radius: *radius }),
        PipelineOp::BoxBlurXY {
            radius_x,
            radius_y,
            passes,
        } => Ok(FilterRequest::BoxBlurXY {
            radius_x: *radius_x,
            radius_y: *radius_y,
            passes: *passes,
        }),
        PipelineOp::MedianFilter { size } => Ok(FilterRequest::MedianFilter { size: *size }),
        PipelineOp::MaxFilter { size } => Ok(FilterRequest::MaxFilter { size: *size }),
        PipelineOp::MinFilter { size } => Ok(FilterRequest::MinFilter { size: *size }),
        PipelineOp::RankFilter { size, rank } => Ok(FilterRequest::RankFilter {
            size: *size,
            rank: *rank,
        }),
        _ => Err(PilError::ValueError("expected filter operation".into())),
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    inputs: OperationInputs<'a>,
    op: &PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let request = request(op)?;
    let operation = request.operation();
    let mode = inputs.mode();
    let strategy = FilterModeStrategy::for_mode(mode);
    let facts = match request {
        FilterRequest::GaussianBlur { sigma } => inputs.facts().with_gaussian_blur(sigma),
        FilterRequest::Filter3x3 {
            kernel,
            scale,
            offset,
        } => inputs.facts().with_filter3x3(&kernel, scale, offset),
        FilterRequest::Filter5x5 {
            kernel,
            scale,
            offset,
        } => inputs.facts().with_filter5x5(&kernel, scale, offset),
        FilterRequest::BoxBlur { radius } => inputs.facts().with_box_blur(radius),
        FilterRequest::BoxBlurXY {
            radius_x,
            radius_y,
            passes,
        } => inputs.facts().with_box_blur_xy(radius_x, radius_y, passes),
        FilterRequest::MedianFilter { size }
        | FilterRequest::MaxFilter { size }
        | FilterRequest::MinFilter { size } => rank_window_facts(inputs, size, None, ctx),
        FilterRequest::RankFilter { size, rank } => {
            rank_window_facts(inputs, size, Some(rank), ctx)
        }
    };
    let selection = match operation.support().for_mode(mode).assess(ctx, facts)? {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "materialized filter request has unresolved support facts".into(),
            ));
        }
    };
    let plan = PreparedFilter {
        image: inputs.image,
        strategy,
        request,
        selection,
        context: *ctx,
    };
    Ok(crate::compute::registry::PreparedOperation::from_filter(
        plan,
    ))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn rank_window_facts(
    inputs: OperationInputs<'_>,
    size: u32,
    rank: Option<u32>,
    context: &ExecutionContext,
) -> StrategyInputs {
    let facts = inputs.facts();
    let DynamicImage::ImageF32(image) = inputs.image else {
        return facts.with_filter_window(size, rank);
    };
    let area = u64::from(size) * u64::from(size);
    let vector_window = size > 0
        && size <= super::f32::ops::MAX_RANK_WINDOW
        && size % 2 == 1
        && image.width() > 0
        && image.height() > 0
        && rank.map_or(true, |rank| u64::from(rank) < area);
    if !vector_window || !super::f32::ops::has_rank_vector_architecture(context) {
        return facts.with_filter_window(size, rank);
    }
    facts.with_f32_rank_window(
        size,
        rank,
        super::f32::ops::rank_compatibility(image.as_raw()),
    )
}

/// Binds each exact raster identity to its Filter support and execution owner.
#[derive(Clone, Copy)]
pub(super) enum FilterModeStrategy {
    One,
    Luma8,
    LumaA8,
    LaPremultiplied8,
    Palette8,
    PaletteAlpha8,
    Rgb8,
    Rgba8,
    RgbPremultiplied8,
    Rgbx8,
    Cmyk8,
    Ycbcr8,
    Lab8,
    Hsv8,
    I32,
    F32,
    I16,
    I16L,
    I16B,
    I16N,
    LumaA16,
    Rgb16,
    Rgba16,
    Rgb32F,
    Rgba32F,
}

impl FilterModeStrategy {
    /// Resolve the exact mode once before support assessment and preparation.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(super) const fn for_mode(mode: Mode) -> Self {
        match mode {
            Mode::One => Self::One,
            Mode::ImageLuma8 => Self::Luma8,
            Mode::ImageLumaA8 => Self::LumaA8,
            Mode::ImageLaPremultiplied8 => Self::LaPremultiplied8,
            Mode::ImagePalette8 => Self::Palette8,
            Mode::ImagePaletteAlpha8 => Self::PaletteAlpha8,
            Mode::ImageRgb8 => Self::Rgb8,
            Mode::ImageRgba8 => Self::Rgba8,
            Mode::ImageRgbPremultiplied8 => Self::RgbPremultiplied8,
            Mode::ImageRgbx8 => Self::Rgbx8,
            Mode::ImageCmyk8 => Self::Cmyk8,
            Mode::ImageYCbCr8 => Self::Ycbcr8,
            Mode::ImageLab8 => Self::Lab8,
            Mode::ImageHsv8 => Self::Hsv8,
            Mode::ImageI32 => Self::I32,
            Mode::ImageF32 => Self::F32,
            Mode::ImageI16 => Self::I16,
            Mode::ImageI16L => Self::I16L,
            Mode::ImageI16B => Self::I16B,
            Mode::ImageI16N => Self::I16N,
            Mode::ImageLumaA16 => Self::LumaA16,
            Mode::ImageRgb16 => Self::Rgb16,
            Mode::ImageRgba16 => Self::Rgba16,
            Mode::ImageRgb32F => Self::Rgb32F,
            Mode::ImageRgba32F => Self::Rgba32F,
        }
    }

    /// Return the source mode represented by this concrete strategy.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(super) const fn mode(self) -> Mode {
        match self {
            Self::One => Mode::One,
            Self::Luma8 => Mode::ImageLuma8,
            Self::LumaA8 => Mode::ImageLumaA8,
            Self::LaPremultiplied8 => Mode::ImageLaPremultiplied8,
            Self::Palette8 => Mode::ImagePalette8,
            Self::PaletteAlpha8 => Mode::ImagePaletteAlpha8,
            Self::Rgb8 => Mode::ImageRgb8,
            Self::Rgba8 => Mode::ImageRgba8,
            Self::RgbPremultiplied8 => Mode::ImageRgbPremultiplied8,
            Self::Rgbx8 => Mode::ImageRgbx8,
            Self::Cmyk8 => Mode::ImageCmyk8,
            Self::Ycbcr8 => Mode::ImageYCbCr8,
            Self::Lab8 => Mode::ImageLab8,
            Self::Hsv8 => Mode::ImageHsv8,
            Self::I32 => Mode::ImageI32,
            Self::F32 => Mode::ImageF32,
            Self::I16 => Mode::ImageI16,
            Self::I16L => Mode::ImageI16L,
            Self::I16B => Mode::ImageI16B,
            Self::I16N => Mode::ImageI16N,
            Self::LumaA16 => Mode::ImageLumaA16,
            Self::Rgb16 => Mode::ImageRgb16,
            Self::Rgba16 => Mode::ImageRgba16,
            Self::Rgb32F => Mode::ImageRgb32F,
            Self::Rgba32F => Mode::ImageRgba32F,
        }
    }

    /// Resolve support through the owner that also executes this mode.
    // VERIFY: source=reviewed@2027-01-01/palette-blur-contract; parity=pending; benchmark=pending
    pub(super) fn support(self, operation: OperationId) -> ModeSupport {
        if operation == OperationId::ModeFilter {
            return self.mode_filter_support();
        }
        if operation == OperationId::ImagingCorePaletteRankFilter {
            return self.imaging_core_palette_rank_filter_support();
        }
        match self {
            Self::One => super::one::ops::support(operation),
            Self::Luma8 => super::luma8::ops::support(operation),
            Self::LumaA8 => super::luma_a8::ops::support(operation),
            Self::LaPremultiplied8 => super::la_premultiplied8::ops::support(operation),
            Self::Palette8 => {
                if matches!(
                    operation,
                    OperationId::GaussianBlur | OperationId::BoxBlur | OperationId::BoxBlurXY
                ) {
                    rejected(self.mode(), "image has wrong mode")
                } else {
                    rejected(self.mode(), PALETTE_MODE)
                }
            }
            Self::PaletteAlpha8 => super::palette_alpha8::ops::support(operation),
            Self::Rgb8 => super::rgb8::ops::support(operation),
            Self::Rgba8 => super::rgba8::ops::support(operation),
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::support(operation),
            Self::Rgbx8 => super::rgbx8::ops::support(operation),
            Self::Cmyk8 => super::cmyk8::ops::support(operation),
            Self::Ycbcr8 => super::ycbcr8::ops::support(operation),
            Self::Lab8 => super::lab8::ops::support(operation),
            Self::Hsv8 => super::hsv8::ops::support(operation),
            Self::I32 => super::i32::ops::support(operation),
            Self::F32 => super::f32::ops::support(operation),
            Self::I16 => super::i16::ops::support(operation),
            Self::I16L => super::i16l::ops::support(operation),
            Self::I16B => super::i16b::ops::support(operation),
            Self::I16N => super::i16n::ops::support(operation),
            Self::LumaA16 | Self::Rgb16 | Self::Rgba16 | Self::Rgb32F | Self::Rgba32F => {
                rejected(self.mode(), INTERNAL_MODE)
            }
        }
    }

    /// Declare the private ImagingCore palette rank filter's P-only contract.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn imaging_core_palette_rank_filter_support(self) -> ModeSupport {
        match self {
            Self::Palette8 => super::palette8::ops::imaging_core_rank_filter_support(),
            _ => rejected(
                self.mode(),
                "private ImagingCore palette rank filter requires P mode",
            ),
        }
    }

    /// Declare the exact public ModeFilter contract for this mode.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(super) fn mode_filter_support(self) -> ModeSupport {
        match self {
            Self::One => super::one::ops::mode_filter_support(),
            Self::Luma8 => super::luma8::ops::mode_filter_support(),
            Self::LumaA8 => super::luma_a8::ops::mode_filter_support(),
            Self::LaPremultiplied8 => super::la_premultiplied8::ops::mode_filter_support(),
            Self::Palette8 => super::palette8::ops::mode_filter_support(),
            Self::PaletteAlpha8 => super::palette_alpha8::ops::mode_filter_support(),
            Self::Rgb8 => super::rgb8::ops::mode_filter_support(),
            Self::Rgba8 => super::rgba8::ops::mode_filter_support(),
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::mode_filter_support(),
            Self::Rgbx8 => super::rgbx8::ops::mode_filter_support(),
            Self::Cmyk8 => super::cmyk8::ops::mode_filter_support(),
            Self::Ycbcr8 => super::ycbcr8::ops::mode_filter_support(),
            Self::Lab8 => super::lab8::ops::mode_filter_support(),
            Self::Hsv8 => super::hsv8::ops::mode_filter_support(),
            _ => rejected(self.mode(), WRONG_UNSHARP_MODE),
        }
    }

    /// Declare the direct UnsharpMask blend contract for this mode.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(super) fn unsharp_support(self) -> ModeSupport {
        match self {
            Self::Rgb8 => super::rgb8::ops::unsharp_mask_support(),
            Self::Luma8
            | Self::LumaA8
            | Self::LaPremultiplied8
            | Self::Rgba8
            | Self::RgbPremultiplied8
            | Self::Rgbx8
            | Self::Cmyk8 => {
                ModeSupport::serial(OperationId::UnsharpMask, self.mode(), UNSHARP_INPUTS)
            }
            _ => rejected(self.mode(), WRONG_UNSHARP_MODE),
        }
    }

    /// Execute the prepared UnsharpMask blend through its admitted mode owner.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(super) fn execute_unsharp_blend(
        self,
        selection: &StrategySelection,
        original: &[u8],
        blurred_output: &mut [u8],
        percent: i32,
        threshold: i32,
    ) -> Result<(), PilError> {
        if selection.implementation.architecture != crate::compute::Architecture::Default {
            if !matches!(self, Self::Rgb8) {
                return Err(PilError::InternalError(
                    "UnsharpMask selected an architecture outside RGB mode".into(),
                ));
            }
            if super::rgb8::ops::execute_unsharp_blend(
                selection,
                original,
                blurred_output,
                threshold,
            ) {
                return Ok(());
            }
        }
        super::helpers::blend_unsharp_native_bytes(original, blurred_output, percent, threshold)
    }

    /// Execute a prepared filter through this mode's implementation owner.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(super) fn execute(
        self,
        image: &DynamicImage,
        request: FilterRequest,
        selection: &StrategySelection,
        context: &ExecutionContext,
    ) -> Result<DynamicImage, PilError> {
        match self {
            Self::One => super::one::ops::execute(image, request, selection),
            Self::Luma8 => super::luma8::ops::execute(image, request, selection),
            Self::LumaA8 => super::luma_a8::ops::execute(image, request, selection),
            Self::LaPremultiplied8 => {
                super::la_premultiplied8::ops::execute(image, request, selection)
            }
            Self::PaletteAlpha8 => super::palette_alpha8::ops::execute(image, request, selection),
            Self::Rgb8 => super::rgb8::ops::execute(image, request, selection),
            Self::Rgba8 => super::rgba8::ops::execute(image, request, selection, context),
            Self::RgbPremultiplied8 => {
                super::rgb_premultiplied8::ops::execute(image, request, selection)
            }
            Self::Rgbx8 => super::rgbx8::ops::execute(image, request, selection),
            Self::Cmyk8 => super::cmyk8::ops::execute(image, request, selection),
            Self::Ycbcr8 => super::ycbcr8::ops::execute(image, request, selection),
            Self::Lab8 => super::lab8::ops::execute(image, request, selection),
            Self::Hsv8 => super::hsv8::ops::execute(image, request, selection),
            Self::I32 => super::i32::ops::execute(image, request, selection),
            Self::F32 => super::f32::ops::execute(image, request, selection),
            Self::I16 => super::i16::ops::execute(image, request, selection),
            Self::I16L => super::i16l::ops::execute(image, request, selection),
            Self::I16B => super::i16b::ops::execute(image, request, selection),
            Self::I16N => super::i16n::ops::execute(image, request, selection),
            Self::Palette8
            | Self::LumaA16
            | Self::Rgb16
            | Self::Rgba16
            | Self::Rgb32F
            | Self::Rgba32F => Err(PilError::InternalError(
                "rejected raster mode reached prepared filter execution".into(),
            )),
        }
    }

    /// Execute the architecture-selected blur through its exact mode owner.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(super) fn execute_architecture_blur(
        self,
        image: &DynamicImage,
        request: FilterRequest,
        selection: &StrategySelection,
        context: &ExecutionContext,
    ) -> Result<DynamicImage, PilError> {
        match self {
            Self::Luma8 => {
                super::luma8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::LumaA8 => {
                super::luma_a8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::Rgb8 => {
                super::rgb8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::Rgba8 => {
                super::rgba8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::execute_architecture_blur(
                image, request, selection, context,
            ),
            Self::Rgbx8 => {
                super::rgbx8::ops::execute_architecture_blur(image, request, selection, context)
            }
            _ => Err(PilError::InternalError(
                "native-byte blur selected an architecture outside its exact mode owners".into(),
            )),
        }
    }

    /// Execute ModeFilter through the same mode owner that declares support.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(super) fn execute_mode_filter(
        self,
        image: &DynamicImage,
        size: u32,
    ) -> Result<DynamicImage, PilError> {
        match self {
            Self::One => super::one::ops::execute_mode_filter(image, size),
            Self::Luma8 => super::luma8::ops::execute_mode_filter(image, size),
            Self::LumaA8 => super::luma_a8::ops::execute_mode_filter(image, size),
            Self::LaPremultiplied8 => {
                super::la_premultiplied8::ops::execute_mode_filter(image, size)
            }
            Self::Palette8 => super::palette8::ops::execute_mode_filter(image, size),
            Self::PaletteAlpha8 => super::palette_alpha8::ops::execute_mode_filter(image, size),
            Self::Rgb8 => super::rgb8::ops::execute_mode_filter(image, size),
            Self::Rgba8 => super::rgba8::ops::execute_mode_filter(image, size),
            Self::RgbPremultiplied8 => {
                super::rgb_premultiplied8::ops::execute_mode_filter(image, size)
            }
            Self::Rgbx8 => super::rgbx8::ops::execute_mode_filter(image, size),
            Self::Cmyk8 => super::cmyk8::ops::execute_mode_filter(image, size),
            Self::Ycbcr8 => super::ycbcr8::ops::execute_mode_filter(image, size),
            Self::Lab8 => super::lab8::ops::execute_mode_filter(image, size),
            Self::Hsv8 => super::hsv8::ops::execute_mode_filter(image, size),
            _ => Err(PilError::InternalError(
                "rejected raster mode reached prepared ModeFilter execution".into(),
            )),
        }
    }
}
