use super::callbacks::{ImageOpsPadAxis, ImageOpsPadCallbacks};
use super::{
    contain_returns_empty_image, native_geometry_color_input, pad_containment_dimensions,
    parse_imageops_filter,
};
use crate::compute::registry::support::{InputContract, ModeSupport, OperationId, PadFillRule};
use crate::error::PilError;
use crate::image::Image;
use crate::ops::imageops::{
    CenteringInput, ImageOpsColor, resolve_imageops_color, resolve_pad_palette_fill,
};
use crate::ops::resize::{ResampleInput, parse_resample};
use crate::pipeline::{NativeColorInput, PipelineOp};
use crate::raster::Mode;

/// Contain geometry evaluated before Image.resize parses the filter.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct PadGeometryPreflight {
    width: u32,
    height: u32,
    source_width: u32,
    source_height: u32,
    containment_dimensions: Option<(u32, u32)>,
    containment_axes: Option<(bool, bool)>,
}

impl PadGeometryPreflight {
    pub(crate) fn contain_returns_empty_image(&self) -> bool {
        self.containment_dimensions
            .is_some_and(contain_returns_empty_image)
    }
}

/// Validated mode-independent inputs for the ImageOps.pad orchestration.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct PadPreflight {
    geometry: PadGeometryPreflight,
    filter: crate::pipeline::ResampleFilter,
    filter_was_none: bool,
    filter_code: Option<i64>,
}

impl PadPreflight {
    /// Returns the original Pillow code after validation, preserving `None`.
    pub fn normalized_filter_code(&self) -> Option<i64> {
        self.filter_code
    }

    /// Whether Pad will construct and fill a canvas after `contain`.
    pub fn needs_padding(&self) -> bool {
        self.geometry.containment_axes != Some((false, false))
    }

    /// Returns the contain axes on which Pillow will place padding.
    pub fn padded_axes(&self) -> (bool, bool) {
        self.geometry.containment_axes.unwrap_or((true, true))
    }

    /// Returns each output-axis gap left after contain sizing.
    pub fn padding_gaps(&self) -> (u32, u32) {
        let (content_width, content_height) = self.contained_size();
        let geometry = self.geometry;
        (
            geometry.width.saturating_sub(content_width),
            geometry.height.saturating_sub(content_height),
        )
    }

    /// Returns the exact dimensions produced by Pillow's contain step.
    pub fn contained_size(&self) -> (u32, u32) {
        self.geometry
            .containment_dimensions
            .unwrap_or((self.geometry.source_width, self.geometry.source_height))
    }

    /// Validates `Image.new`'s fill before Pillow indexes centering.
    pub fn validate_fill(&self, image: &Image, color: &ImageOpsColor) -> Result<(), PilError> {
        if !self.needs_padding() {
            return Ok(());
        }
        let _ = prepare_pad_fill(image, *self, color.clone())?;
        Ok(())
    }
}

/// Fill resolution completed before ImageOps.pad reads Python centering.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct PadFillPreflight {
    mode: crate::raster::Mode,
    color: Option<(u8, u8, u8, u8)>,
    native_color: Option<NativeColorInput>,
    output_palette: Option<(Vec<u8>, Option<Vec<u8>>, Option<crate::image::PaletteData>)>,
    color_was_none: bool,
}

/// Resolves native and palette fills before a host centering callback runs.
#[doc(hidden)]
pub fn pad_fill_preflight(
    image: &Image,
    preflight: PadPreflight,
    color: ImageOpsColor,
) -> Result<PadFillPreflight, PilError> {
    prepare_pad_fill(image, preflight, color)
}

/// Builds the lazy contained image used if palette allocation needs its histogram.
// Pillow's public PA allocator scans the combined index/alpha histogram. If it
// finds an unused alpha-bin position above 255, it raises ValueError; keep that
// output/fault contract rather than narrowing the search to index bins.
// TODO(pillow-rs#3ptb): add PA full-palette parity for unused alpha-bin slots.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn pad_palette_histogram_image(
    image: &Image,
    preflight: PadPreflight,
) -> Result<Option<Image>, PilError> {
    let mode = image.mode_identity()?;
    if !preflight.needs_padding() || !matches!(mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
    {
        return Ok(None);
    }

    let (width, height) = preflight.contained_size();
    if contain_returns_empty_image((width, height)) {
        return Image::new_empty_with_mode(width, height, mode).map(Some);
    }
    if image.size()? == (width, height) {
        return Ok(Some(image.clone()));
    }

    let filter =
        crate::compute::pool_cpu::ops::resize::ops::effective_filter(mode, preflight.filter);
    Ok(Some(Image::push_op(
        image,
        PipelineOp::Resize {
            w: width,
            h: height,
            filter,
        },
    )))
}

/// Runs the custom-protocol Pad fallback while keeping its decisions in core.
#[doc(hidden)]
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub fn pad_fallback_with_callbacks<C: ImageOpsPadCallbacks>(
    callbacks: &mut C,
    size: &C::Value,
    method: &C::Value,
    color: &C::Value,
    centering: &C::Value,
) -> Result<C::Image, C::Error> {
    let resized = callbacks.contain(size, method)?;
    if callbacks.resized_size_matches(&resized, size)? {
        return Ok(resized);
    }

    let mut output = callbacks.new_canvas_for_resized(&resized, size, color)?;
    if !callbacks.new_canvas_for_resized_handles_palette_and_transparency()
        && callbacks.resized_palette_is_truthy(&resized)?
    {
        let palette = callbacks.resized_palette(&resized)?;
        if !callbacks.palette_is_none(&palette)? {
            callbacks.put_palette(&mut output, &palette)?;
        }
    }

    let axis = if callbacks.width_differs(&resized, size)? {
        ImageOpsPadAxis::Horizontal
    } else {
        ImageOpsPadAxis::Vertical
    };
    let offset = callbacks.centered_offset(axis, &resized, size, centering)?;
    callbacks.paste_at(&mut output, &resized, axis, &offset)?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn prepare_pad_fill(
    image: &Image,
    preflight: PadPreflight,
    color: ImageOpsColor,
) -> Result<PadFillPreflight, PilError> {
    let mode = image.mode_identity()?;
    if !preflight.needs_padding() {
        return Ok(PadFillPreflight {
            mode,
            color: None,
            native_color: None,
            output_palette: None,
            color_was_none: matches!(color, ImageOpsColor::None),
        });
    }
    let fill_rule = pad_fill_rule(mode)?;
    let native_color = match fill_rule {
        PadFillRule::NativeU16 | PadFillRule::CoreOnlyU16 | PadFillRule::NativeF32 => {
            native_geometry_color_input(&color)
        }
        PadFillRule::ModeEncodedBytes | PadFillRule::PaletteIndexOrColor => None,
    };
    let palette = resolve_pad_palette_fill(fill_rule, &color)?;
    let (resolved_color, palette_output) = match palette {
        Some((index, palette, alpha, data)) => (
            Some(super::color::palette_index_fill_color(index, mode)),
            Some((palette, Some(alpha), Some(data))),
        ),
        None => (resolve_imageops_color(color.clone(), mode)?, None),
    };
    let output_palette = if matches!(
        mode,
        crate::raster::Mode::ImagePalette8 | crate::raster::Mode::ImagePaletteAlpha8
    ) {
        let output = match palette_output {
            Some(output) => output,
            None if image.has_attached_palette() => (
                image.try_palette()?.unwrap_or_default(),
                image.palette_alpha(),
                image.palette_data().cloned(),
            ),
            None => (
                Vec::new(),
                Some(Vec::new()),
                Some(crate::image::PaletteData::Rgb),
            ),
        };
        Some(output)
    } else {
        palette_output
    };
    Ok(PadFillPreflight {
        mode,
        color: resolved_color,
        native_color,
        output_palette,
        color_was_none: matches!(color, ImageOpsColor::None),
    })
}

/// Resolve `ImageOps.pad` centering only after `contain` has determined that
/// padding is needed.
///
/// Pillow indexes only the coordinate for the axis that receives padding. A
/// one-element sequence is therefore valid when width is padded, and extra
/// sequence values are ignored. This is deliberately separate from
/// `ImageOps.fit`, which unpacks both coordinates before doing any work.
fn resolve_pad_centering(
    input: CenteringInput,
    width_padded: bool,
    height_padded: bool,
) -> Result<(f64, f64), PilError> {
    match input {
        CenteringInput::Default => Ok((0.5, 0.5)),
        CenteringInput::Scalar(_) => Err(PilError::TypeError(
            "'float' object is not subscriptable".into(),
        )),
        CenteringInput::Invalid => Err(PilError::TypeError(
            "'NoneType' object is not subscriptable".into(),
        )),
        CenteringInput::PadPosition(_, _) => Err(PilError::InternalError(
            "resolved Pad position reached centering normalization".into(),
        )),
        CenteringInput::Values(values) => {
            let x = if width_padded {
                values
                    .first()
                    .copied()
                    .ok_or_else(|| PilError::IndexError("tuple index out of range".into()))?
            } else {
                0.5
            };
            let y = if height_padded {
                values
                    .get(1)
                    .copied()
                    .ok_or_else(|| PilError::IndexError("tuple index out of range".into()))?
            } else {
                0.5
            };
            Ok((x, y))
        }
    }
}

/// Computes `ImageOps.contain` geometry before `Image.resize` parses filter.
pub fn pad_geometry_preflight(
    image: &Image,
    w: u32,
    h: u32,
) -> Result<PadGeometryPreflight, PilError> {
    let (source_width, source_height) = image.size()?;
    let dimensions = Some(pad_containment_dimensions(
        source_width,
        source_height,
        w,
        h,
    ));
    let containment_axes = dimensions.map(|(new_w, new_h)| (new_w != w, new_h != h));
    Ok(PadGeometryPreflight {
        width: w,
        height: h,
        source_width,
        source_height,
        containment_dimensions: dimensions,
        containment_axes,
    })
}

fn validate_pad_resize_dimensions(geometry: PadGeometryPreflight) -> Result<(), PilError> {
    if geometry.contain_returns_empty_image() {
        return Ok(());
    }
    let PadGeometryPreflight {
        width,
        height,
        source_width,
        source_height,
        containment_dimensions,
        ..
    } = geometry;
    if width == 0 && !(source_width == 0 && source_height == height) {
        return Err(PilError::ValueError("height and width must be > 0".into()));
    }
    if let Some((new_w, new_h)) = containment_dimensions {
        let zero_axis = new_w == 0 || new_h == 0;
        let zero_width_source_resize = source_width == 0 && new_h == source_height;
        if zero_axis && !zero_width_source_resize {
            return Err(PilError::ValueError("height and width must be > 0".into()));
        }
    }
    Ok(())
}

/// Parses the filter and validates the dimensions passed to Image.resize.
pub fn pad_filter_preflight(
    geometry: PadGeometryPreflight,
    filter: Option<ResampleInput>,
) -> Result<PadPreflight, PilError> {
    let filter_was_none = filter.is_none();
    let filter_code = match &filter {
        Some(ResampleInput::Code(code)) => Some(*code),
        Some(ResampleInput::Name(_)) | None => None,
    };
    let filter = if geometry.contain_returns_empty_image() {
        parse_imageops_filter(None)?
    } else {
        parse_imageops_filter(filter)?
    };
    validate_pad_resize_dimensions(geometry)?;
    Ok(PadPreflight {
        geometry,
        filter,
        filter_was_none,
        filter_code,
    })
}

/// Validates contain geometry, then the filter and dimensions for Resize.
pub fn pad_preflight_with_input(
    image: &Image,
    w: u32,
    h: u32,
    filter: Option<ResampleInput>,
) -> Result<PadPreflight, PilError> {
    let geometry = pad_geometry_preflight(image, w, h)?;
    pad_filter_preflight(geometry, filter)
}

/// Executes Pad using a previously validated filter and containment plan.
pub fn pad_with_preflight(
    image: &Image,
    preflight: PadPreflight,
    color: ImageOpsColor,
    centering: CenteringInput,
) -> Result<(Image, bool), PilError> {
    let fill = prepare_pad_fill(image, preflight, color)?;
    pad_with_preflight_and_fill(image, preflight, fill, centering)
}

/// Executes Pad after its fill has been resolved before host centering hooks.
// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
#[doc(hidden)]
pub fn pad_with_preflight_and_fill(
    image: &Image,
    preflight: PadPreflight,
    fill: PadFillPreflight,
    centering: CenteringInput,
) -> Result<(Image, bool), PilError> {
    if let Some((contained, preflight)) = resize_after_pad_preflight_mutation(image, preflight)? {
        return pad_with_resolved_preflight(&contained, preflight, fill, centering);
    }
    pad_with_resolved_preflight(image, preflight, fill, centering)
}

/// Keeps Pillow's pre-coercion contain dimensions if a filter callback changed
/// the wrapped source before `Image.resize` receives it.
fn resize_after_pad_preflight_mutation(
    image: &Image,
    preflight: PadPreflight,
) -> Result<Option<(Image, PadPreflight)>, PilError> {
    let geometry = preflight.geometry;
    let planned_source_size = (geometry.source_width, geometry.source_height);
    if image.size()? == planned_source_size {
        return Ok(None);
    }

    let (width, height) = geometry.containment_dimensions.ok_or_else(|| {
        PilError::InternalError("Pad preflight omitted valid contain dimensions".into())
    })?;
    let mode = image.mode_identity()?;
    let filter =
        crate::compute::pool_cpu::ops::resize::ops::effective_filter(mode, preflight.filter);
    let contained = Image::push_op(
        image,
        PipelineOp::Resize {
            w: width,
            h: height,
            filter,
        },
    );
    let preflight = PadPreflight {
        geometry: PadGeometryPreflight {
            source_width: width,
            source_height: height,
            ..geometry
        },
        ..preflight
    };
    Ok(Some((contained, preflight)))
}

fn pad_contained_result(
    image: &Image,
    source: &Image,
    preflight: PadPreflight,
    contains_empty: bool,
) -> Result<Option<(Image, bool)>, PilError> {
    let geometry = preflight.geometry;
    if geometry.containment_axes != Some((false, false)) {
        return Ok(None);
    }

    if contains_empty {
        return Ok(Some((source.clone(), true)));
    }
    if (geometry.source_width, geometry.source_height) == (geometry.width, geometry.height) {
        // ImageOps.pad returns an independent copy for an exact identity.
        return Ok(Some((image.copy(), true)));
    }
    Ok(Some((
        Image::push_op(
            source,
            PipelineOp::Pad {
                w: geometry.width,
                h: geometry.height,
                filter: preflight.filter,
                color: None,
                centering: (0.5, 0.5),
            },
        ),
        true,
    )))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn pad_with_resolved_preflight(
    image: &Image,
    preflight: PadPreflight,
    fill: PadFillPreflight,
    centering: CenteringInput,
) -> Result<(Image, bool), PilError> {
    if image.mode_identity()? != fill.mode {
        return Err(PilError::InternalError(
            "Pad fill was prepared for a different image mode".into(),
        ));
    }
    let PadPreflight {
        geometry: planned_geometry,
        filter,
        filter_was_none,
        ..
    } = preflight;
    let PadGeometryPreflight {
        width: w,
        height: h,
        ..
    } = planned_geometry;
    // TODO(pillow-rs#3ptb): verify copied palette mode/data, contained-image
    // histogram allocation, wrapper transparency metadata, callback-driven
    // writes, and `getdata` identity against frozen public parity cases.
    let contained_size = planned_geometry.containment_dimensions.unwrap_or((
        planned_geometry.source_width,
        planned_geometry.source_height,
    ));
    let contains_empty = contain_returns_empty_image(contained_size);
    let empty_source = if contains_empty {
        Some(Image::new_empty_with_mode(
            contained_size.0,
            contained_size.1,
            fill.mode,
        )?)
    } else {
        None
    };
    let source = empty_source.as_ref().unwrap_or(image);
    if let Some(result) = pad_contained_result(image, source, preflight, contains_empty)? {
        return Ok(result);
    }

    let color = fill.color;
    let output_palette = fill.output_palette;
    // Image.new validates the fill before ImageOps.pad indexes centering.
    let (centering, position) = resolve_pad_centering_position(preflight, centering)?;
    if contains_empty && (w == 0 || h == 0) {
        let mut result = Image::new_empty_with_mode(w, h, fill.mode)?;
        attach_pad_output_palette(&mut result, output_palette)?;
        return Ok((result, contained_size == (w, h)));
    }
    if position.is_none() && filter_was_none && fill.color_was_none && centering == (0.5, 0.5) {
        let mut result = pad(source, w, h, None, color, centering)?;
        if contains_empty {
            result = inherit_pad_execution_route(result, image);
        }
        result.suppress_pipeline_source_info();
        attach_pad_output_palette(&mut result, output_palette)?;
        return Ok((result, false));
    }
    let op = if let Some(position) = position {
        PipelineOp::PadPositioned {
            w,
            h,
            filter,
            color,
            native_color: fill.native_color,
            position,
        }
    } else {
        match fill.native_color {
            Some(input) => PipelineOp::PadTyped {
                w,
                h,
                filter,
                color,
                input,
                centering,
            },
            None => PipelineOp::Pad {
                w,
                h,
                filter,
                color,
                centering,
            },
        }
    };
    let mut output = Image::push_op(source, op);
    if contains_empty {
        output = inherit_pad_execution_route(output, image);
    }
    output.suppress_pipeline_source_info();
    attach_pad_output_palette(&mut output, output_palette)?;
    Ok((output, false))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn attach_pad_output_palette(
    output: &mut Image,
    palette: Option<(Vec<u8>, Option<Vec<u8>>, Option<crate::image::PaletteData>)>,
) -> Result<(), PilError> {
    if let Some((palette, alpha, data)) = palette {
        output.set_indexed_output_palette(palette, alpha, data)?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn resolve_pad_centering_position(
    preflight: PadPreflight,
    centering: CenteringInput,
) -> Result<((f64, f64), Option<(i32, i32)>), PilError> {
    let (width_padded, height_padded) = preflight.padded_axes();
    match centering {
        CenteringInput::PadPosition(x, y) => {
            let content_size = preflight.contained_size();
            validate_pad_paste_position((x, y), content_size)?;
            Ok(((0.5, 0.5), Some((x, y))))
        }
        centering => Ok((
            resolve_pad_centering(centering, width_padded, height_padded)?,
            None,
        )),
    }
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn inherit_pad_execution_route(output: Image, source: &Image) -> Image {
    let backend = source.backend();
    match source.injected_execution_context() {
        Some(context) => output.with_backend_and_execution_context(backend, context),
        None => match backend {
            Some(backend) => output.use_backend(backend),
            None => output,
        },
    }
}

fn validate_pad_paste_position(
    (x, y): (i32, i32),
    (width, height): (u32, u32),
) -> Result<(), PilError> {
    let right = i64::from(x) + i64::from(width);
    let lower = i64::from(y) + i64::from(height);
    if i32::try_from(right).is_err() || i32::try_from(lower).is_err() {
        return Err(PilError::OverflowError(
            "signed integer is greater than maximum".into(),
        ));
    }
    Ok(())
}

fn pad_fill_rule(mode: crate::raster::Mode) -> Result<PadFillRule, PilError> {
    let inputs = match OperationId::Pad.support().for_mode(mode) {
        ModeSupport::Supported { inputs, .. } => inputs,
        ModeSupport::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
    };
    inputs
        .iter()
        .find_map(|input| match input {
            InputContract::PadFill(rule) => Some(*rule),
            _ => None,
        })
        .ok_or_else(|| {
            PilError::InternalError("Pad support omitted its exact-mode fill rule".into())
        })
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
/// Resizes and pads an image to exactly `(w, h)`.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when `filter` is unknown.
pub fn pad(
    image: &Image,
    w: u32,
    h: u32,
    filter: Option<&str>,
    color: Option<(u8, u8, u8, u8)>,
    centering: (f64, f64),
) -> Result<Image, PilError> {
    let geometry = pad_geometry_preflight(image, w, h)?;
    let contains_empty = geometry.contain_returns_empty_image();
    let filter = if contains_empty {
        parse_resample(None)?
    } else {
        parse_resample(filter)?
    };
    let content_size = geometry
        .containment_dimensions
        .unwrap_or((geometry.source_width, geometry.source_height));
    let empty_source = if contains_empty {
        Some(Image::new_empty_with_mode(
            content_size.0,
            content_size.1,
            image.mode_identity()?,
        )?)
    } else {
        None
    };
    let source = empty_source.as_ref().unwrap_or(image);
    if contains_empty && (w == 0 || h == 0) {
        return Image::new_empty_with_mode(w, h, image.mode_identity()?);
    }
    if w > 0 && h > 0 && image.size()? == (w, h) {
        // `ImageOps.pad` returns an independent copy when no resize or border
        // is needed. Skip a queued Pad pass so every backend avoids the
        // identity placement work, including callers below the Python facade.
        return Ok(if contains_empty {
            source.clone()
        } else {
            image.copy()
        });
    }
    let mut output = Image::push_op(
        source,
        PipelineOp::Pad {
            w,
            h,
            filter,
            color,
            centering,
        },
    );
    if contains_empty {
        output = inherit_pad_execution_route(output, image);
    }
    if geometry.containment_axes != Some((false, false)) {
        output.suppress_pipeline_source_info();
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
/// `ImageOps.pad` with filter and centering validation owned by core.
pub fn pad_with_input(
    image: &Image,
    w: u32,
    h: u32,
    filter: Option<ResampleInput>,
    color: ImageOpsColor,
    centering: CenteringInput,
) -> Result<Image, PilError> {
    pad_with_input_and_containment(image, w, h, filter, color, centering)
        .map(|(result, _is_contained)| result)
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
/// `ImageOps.pad` plus whether the result is its metadata-preserving contain
/// result or a newly created padded canvas.
pub fn pad_with_input_and_containment(
    image: &Image,
    w: u32,
    h: u32,
    filter: Option<ResampleInput>,
    color: ImageOpsColor,
    centering: CenteringInput,
) -> Result<(Image, bool), PilError> {
    let preflight = pad_preflight_with_input(image, w, h, filter)?;
    pad_with_preflight(image, preflight, color, centering)
}
