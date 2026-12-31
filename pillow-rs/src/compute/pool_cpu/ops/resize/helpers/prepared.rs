//! Prepared Resize mode and architecture execution plans.

use super::{BOXED_SUPPORT, SUPPORT};
use crate::compute::{
    Architecture, ExecutionContext,
    registry::support::{
        ModeSupport, OperationId, OperationInputs, StrategyInputs, StrategySelection,
        SupportAssessment,
    },
};
use crate::error::PilError;
use crate::pipeline::{PipelineOp, ResampleFilter};
use crate::raster::{DynamicImage, Mode};

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn effective_filter(mode: Mode, requested: ResampleFilter) -> ResampleFilter {
    match mode {
        Mode::One => super::super::one::ops::effective_filter(requested),
        Mode::ImagePalette8 => super::super::palette8::ops::effective_filter(requested),
        Mode::ImageLuma8
        | Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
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
        | Mode::ImageRgba32F => requested,
    }
}

#[derive(Clone, Copy)]
enum ResizeRequest {
    Standard {
        filter: ResampleFilter,
    },
    Boxed {
        filter: ResampleFilter,
        bounds: (f64, f64, f64, f64),
        reducing_gap: Option<f64>,
    },
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn reducing_gap_support(mode: Mode) -> Option<ModeSupport> {
    match super::select_reducing_gap_child(mode, false, true) {
        Some((OperationId::ResizeBoxed, Some(support))) => Some(support),
        _ => None,
    }
}

/// Exact mode and architecture choice retained through execution.
pub(crate) struct PreparedResize<'a> {
    image: &'a DynamicImage,
    context: ExecutionContext,
    width: u32,
    height: u32,
    request: ResizeRequest,
    selection: StrategySelection,
}

impl PreparedResize<'_> {
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn supports_pad_window(&self) -> bool {
        let filtered = matches!(
            self.request,
            ResizeRequest::Standard { filter } if !matches!(filter, ResampleFilter::Nearest)
        );
        match self.image {
            DynamicImage::ImageLuma8(_) => {
                super::super::luma8::ops::supports_pad_window(&self.selection, filtered)
            }
            DynamicImage::ImageRgbx8(_) => {
                super::super::rgbx8::ops::supports_pad_window(&self.selection, filtered)
            }
            _ => false,
        }
    }

    /// Executes the retained mode and architecture strategy into a Pad window.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn execute_into_pad_window(&self, output: &mut [u8]) -> Result<bool, PilError> {
        if !self.supports_pad_window() {
            return Ok(false);
        }
        let ResizeRequest::Standard { filter } = self.request else {
            return Ok(false);
        };
        match self.image {
            DynamicImage::ImageLuma8(image) => super::super::luma8::ops::execute_into_pad_window(
                image,
                self.width,
                self.height,
                filter,
                &self.selection,
                output,
            ),
            DynamicImage::ImageRgbx8(image) => super::super::rgbx8::ops::execute_into_pad_window(
                image,
                self.width,
                self.height,
                filter,
                &self.selection,
                output,
            ),
            _ => Ok(false),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        if let ResizeRequest::Boxed {
            filter,
            bounds,
            reducing_gap: Some(gap),
        } = self.request
        {
            if self.selection.implementation.architecture != Architecture::Default {
                return Err(PilError::InternalError(
                    "straight-alpha reducing-gap Resize requires its Default strategy".into(),
                ));
            }
            let mut output = match self.image {
                DynamicImage::ImageLumaA8(image) => {
                    DynamicImage::ImageLumaA8(super::super::luma_a8::ops::resize_with_reducing_gap(
                        image,
                        (self.width, self.height),
                        filter,
                        bounds,
                        gap,
                    )?)
                }
                DynamicImage::ImageRgba8(image) => {
                    DynamicImage::ImageRgba8(super::super::rgba8::ops::resize_with_reducing_gap(
                        image,
                        (self.width, self.height),
                        filter,
                        bounds,
                        gap,
                    )?)
                }
                _ => {
                    return Err(PilError::InternalError(
                        "straight-alpha reducing-gap Resize received a different raster mode"
                            .into(),
                    ));
                }
            };
            super::super::helpers::hidden_lanes::finish(
                self.image,
                &mut output,
                filter,
                Some(bounds),
            )?;
            return Ok(output);
        }
        if let ResizeRequest::Boxed { filter, bounds, .. } = self.request
            && let Some(mut output) = super::super::helpers::tall_boxed::execute(
                self.selection.implementation.mode,
                self.image,
                &self.context,
                (self.width, self.height),
                filter,
                bounds,
            )?
        {
            super::super::helpers::hidden_lanes::finish(
                self.image,
                &mut output,
                filter,
                Some(bounds),
            )?;
            return Ok(output);
        }
        if self.selection.implementation.architecture == Architecture::Default
            && let ResizeRequest::Boxed { filter, bounds, .. } = self.request
            && let Some(cropped) = super::super::helpers::boxed_crop::execute_default(
                super::super::ops::boxed_crop_must_filter_alpha(self.selection.implementation.mode),
                self.image,
                (self.width, self.height),
                filter,
                bounds,
            )?
        {
            return Ok(cropped);
        }
        let (filter, bounds) = match self.request {
            ResizeRequest::Standard { filter } => (filter, None),
            ResizeRequest::Boxed { filter, bounds, .. } => (filter, Some(bounds)),
        };
        let mut output = execute_mode(
            self.image,
            self.context,
            self.width,
            self.height,
            filter,
            bounds,
            self.selection,
        )?;
        super::super::helpers::hidden_lanes::finish(self.image, &mut output, filter, bounds)?;
        Ok(output)
    }

    /// Executes the prepared RGB Resize strategy with exact active source-row
    /// facts supplied by Thumbnail's sparse reducing-gap fusion.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn execute_rgb8_with_sparse_rows(
        self,
        sparse_source_rows: Option<&[bool]>,
    ) -> Result<DynamicImage, PilError> {
        if let ResizeRequest::Boxed { bounds, .. } = self.request
            && sparse_source_rows.is_some()
            && super::super::helpers::tall_boxed::required(
                self.selection.implementation.mode,
                (self.image.width(), self.image.height()),
                (self.width, self.height),
                bounds,
            )
        {
            return self.execute();
        }
        let Some(sparse_source_rows) = sparse_source_rows else {
            return self.execute();
        };
        let (filter, bounds) = match self.request {
            ResizeRequest::Standard { filter } => (filter, None),
            ResizeRequest::Boxed { filter, bounds, .. } => (filter, Some(bounds)),
        };
        let expected_operation = if bounds.is_some() {
            OperationId::ResizeBoxed
        } else {
            OperationId::Resize
        };
        if self.selection.implementation.operation != expected_operation
            || self.selection.implementation.mode != Mode::ImageRgb8
            || self.selection.requested_backend != self.context.backend()
            || self.selection.requested_architecture != self.context.architecture()
        {
            return Err(PilError::InternalError(
                "sparse RGB Thumbnail resize received an incompatible selection".into(),
            ));
        }
        let DynamicImage::ImageRgb8(image) = self.image else {
            return Err(PilError::InternalError(
                "sparse RGB Thumbnail resize received a different mode".into(),
            ));
        };
        let output = super::super::rgb8::ops::resize_with_sparse_rows(
            &self.context,
            &self.selection,
            image,
            self.width,
            self.height,
            bounds,
            filter,
            sparse_source_rows,
        )?;
        let mut output = DynamicImage::ImageRgb8(output);
        super::super::helpers::hidden_lanes::finish(self.image, &mut output, filter, bounds)?;
        Ok(output)
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn execute_mode(
    image: &DynamicImage,
    context: ExecutionContext,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    macro_rules! resize_byte_mode {
        ($variant:ident, $owner:ident, $input:expr) => {
            Ok(DynamicImage::$variant(super::super::$owner::ops::resize(
                &context, &selection, $input, width, height, filter, bounds,
            )?))
        };
    }

    match image {
        DynamicImage::One(input) => resize_byte_mode!(One, one, input),
        DynamicImage::ImageLuma8(input) => resize_byte_mode!(ImageLuma8, luma8, input),
        DynamicImage::ImageLumaA8(input) => resize_byte_mode!(ImageLumaA8, luma_a8, input),
        DynamicImage::ImageLaPremultiplied8(input) => {
            resize_byte_mode!(ImageLaPremultiplied8, la_premultiplied8, input)
        }
        DynamicImage::ImagePalette8(input) => resize_byte_mode!(ImagePalette8, palette8, input),
        DynamicImage::ImagePaletteAlpha8(input) => {
            resize_byte_mode!(ImagePaletteAlpha8, palette_alpha8, input)
        }
        DynamicImage::ImageRgb8(input) => resize_byte_mode!(ImageRgb8, rgb8, input),
        DynamicImage::ImageRgba8(input) => resize_byte_mode!(ImageRgba8, rgba8, input),
        DynamicImage::ImageRgbPremultiplied8(input) => {
            resize_byte_mode!(ImageRgbPremultiplied8, rgb_premultiplied8, input)
        }
        DynamicImage::ImageRgbx8(input) => resize_byte_mode!(ImageRgbx8, rgbx8, input),
        DynamicImage::ImageCmyk8(input) => resize_byte_mode!(ImageCmyk8, cmyk8, input),
        DynamicImage::ImageYCbCr8(input) => resize_byte_mode!(ImageYCbCr8, ycbcr8, input),
        DynamicImage::ImageLab8(input) => resize_byte_mode!(ImageLab8, lab8, input),
        DynamicImage::ImageHsv8(input) => resize_byte_mode!(ImageHsv8, hsv8, input),
        DynamicImage::ImageI32(input) => super::super::i32::ops::resize(
            &context, input, width, height, filter, bounds, &selection,
        ),
        DynamicImage::ImageF32(input) => super::super::f32::ops::resize(
            &context, input, width, height, filter, bounds, &selection,
        ),
        DynamicImage::ImageI16(input) => super::super::i16::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageI16L(input) => super::super::i16l::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageI16B(input) => super::super::i16b::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageI16N(input) => super::super::i16n::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageLumaA16(input) => super::super::luma_a16::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageRgb16(input) => super::super::rgb16::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageRgba16(input) => super::super::rgba16::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageRgb32F(input) => super::super::rgb32f::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
        DynamicImage::ImageRgba32F(input) => super::super::rgba32f::ops::resize_selected(
            &context, &selection, input, width, height, filter, bounds,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn selection(
    support: ModeSupport,
    facts: StrategyInputs,
    ctx: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    match support.assess(ctx, facts)? {
        SupportAssessment::Ready(selection) => Ok(selection),
        SupportAssessment::Rejected { reason, kind, .. } => Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => Err(PilError::InternalError(
            "Resize support remained unresolved after materialization".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn resize_request_facts(
    facts: StrategyInputs,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
) -> StrategyInputs {
    match bounds {
        Some(bounds) => facts.with_boxed_resize(width, height, filter, bounds),
        None => facts.with_resize(width, height, filter, false),
    }
}

/// Prepares a typed Resize dependency for another CPU operation.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare_direct<'a>(
    inputs: OperationInputs<'a>,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
    ctx: &ExecutionContext,
) -> Result<PreparedResize<'a>, PilError> {
    let mode = inputs.mode();
    let filter = effective_filter(mode, filter);
    let bounds = match bounds {
        Some(bounds) => Some(super::super::helpers::boxed_crop::validate_bounds(
            bounds,
            (inputs.image.width(), inputs.image.height()),
        )?),
        None => None,
    };
    let boxed = bounds.is_some();
    let support = if boxed { &BOXED_SUPPORT } else { &SUPPORT };
    let facts = resize_request_facts(inputs.facts(), width, height, filter, bounds);
    let selected = selection(support.for_mode(mode), facts, ctx)?;
    prepare_direct_with_request(
        inputs, width, height, filter, bounds, None, ctx, selected, mode,
    )
}

/// Binds a previously assessed exact-mode Resize selection to its image input.
///
/// Composite operations use this after materializing an intermediate raster;
/// the stored support decision is retained rather than selected a second time.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare_direct_with_selection<'a>(
    inputs: OperationInputs<'a>,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
    ctx: &ExecutionContext,
    selected: StrategySelection,
) -> Result<PreparedResize<'a>, PilError> {
    let mode = inputs.mode();
    prepare_direct_with_request(
        inputs, width, height, filter, bounds, None, ctx, selected, mode,
    )
}

/// Binds a prepared straight-alpha reducing-gap strategy to its image input.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare_direct_with_reducing_gap_selection<'a>(
    inputs: OperationInputs<'a>,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: (f64, f64, f64, f64),
    reducing_gap: f64,
    ctx: &ExecutionContext,
    selected: StrategySelection,
) -> Result<PreparedResize<'a>, PilError> {
    let mode = inputs.mode();
    prepare_direct_with_request(
        inputs,
        width,
        height,
        filter,
        Some(bounds),
        Some(reducing_gap),
        ctx,
        selected,
        mode,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn prepare_direct_with_request<'a>(
    inputs: OperationInputs<'a>,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
    reducing_gap: Option<f64>,
    ctx: &ExecutionContext,
    selected: StrategySelection,
    mode: Mode,
) -> Result<PreparedResize<'a>, PilError> {
    if effective_filter(mode, filter) != filter {
        return Err(PilError::InternalError(
            "prepared Resize selection uses a non-effective mode filter".into(),
        ));
    }
    if reducing_gap.is_some() && reducing_gap_support(mode).is_none() {
        return Err(PilError::InternalError(
            "prepared reducing-gap Resize requires a straight-alpha mode".into(),
        ));
    }
    let bounds = match bounds {
        Some(bounds) => Some(super::super::helpers::boxed_crop::validate_bounds(
            bounds,
            (inputs.image.width(), inputs.image.height()),
        )?),
        None => None,
    };
    let expected_operation = if bounds.is_some() || reducing_gap.is_some() {
        OperationId::ResizeBoxed
    } else {
        OperationId::Resize
    };
    if selected.implementation.operation != expected_operation
        || selected.implementation.mode != mode
        || selected.requested_backend != ctx.backend()
        || selected.requested_architecture != ctx.architecture()
    {
        return Err(PilError::InternalError(
            "prepared Resize selection does not match its bound request".into(),
        ));
    }
    let request = match bounds {
        Some(bounds) => ResizeRequest::Boxed {
            filter,
            bounds,
            reducing_gap,
        },
        None => ResizeRequest::Standard { filter },
    };
    Ok(PreparedResize {
        image: inputs.image,
        context: *ctx,
        width,
        height,
        request,
        selection: selected,
    })
}

/// Prepares ordinary or boxed Resize using the operation's declared support.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    inputs: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let mode = inputs.mode();
    let (width, height, filter, request, support, route_support) = match op {
        PipelineOp::Resize { w, h, filter } => (
            *w,
            *h,
            *filter,
            ResizeRequest::Standard { filter: *filter },
            &SUPPORT,
            None,
        ),
        PipelineOp::ResizeBoxed {
            w,
            h,
            filter,
            box_coords,
            reducing_gap,
        } => {
            let route_support = if reducing_gap.is_some() {
                Some(reducing_gap_support(mode).ok_or_else(|| {
                    PilError::InternalError(
                        "reducing-gap ResizeBoxed is limited to straight-alpha modes".into(),
                    )
                })?)
            } else {
                None
            };
            (
                *w,
                *h,
                *filter,
                ResizeRequest::Boxed {
                    filter: *filter,
                    bounds: *box_coords,
                    reducing_gap: *reducing_gap,
                },
                &BOXED_SUPPORT,
                route_support,
            )
        }
        _ => return Err(PilError::ValueError("expected Resize op".into())),
    };
    let filter = effective_filter(mode, filter);
    let request = match request {
        ResizeRequest::Standard { .. } => ResizeRequest::Standard { filter },
        ResizeRequest::Boxed {
            bounds,
            reducing_gap,
            ..
        } => ResizeRequest::Boxed {
            filter,
            bounds: super::super::helpers::boxed_crop::validate_bounds(
                bounds,
                (inputs.image.width(), inputs.image.height()),
            )?,
            reducing_gap,
        },
    };
    let bounds = match request {
        ResizeRequest::Standard { .. } => None,
        ResizeRequest::Boxed { bounds, .. } => Some(bounds),
    };
    let facts = resize_request_facts(inputs.facts(), width, height, filter, bounds);
    let selected = selection(
        route_support.unwrap_or_else(|| support.for_mode(mode)),
        facts,
        ctx,
    )?;
    let plan = PreparedResize {
        image: inputs.image,
        context: *ctx,
        width,
        height,
        request,
        selection: selected,
    };
    Ok(crate::compute::registry::PreparedOperation::from_resize(
        plan,
    ))
}
