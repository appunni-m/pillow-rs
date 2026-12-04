//! Pillow-compatible `ImageDraw` primitives.
//!
//! [`Draw`] records drawing operations against an [`Image`] and keeps enough
//! mode metadata to convert the drawn result back to the original Pillow mode.
//! Coordinates are integer pixel coordinates. Colors are normalized RGBA byte
//! tuples before mode-specific drawing rules are applied.

use crate::compute::{Backend, ExecutionContext};
use crate::error::PilError;
use crate::image::{Image, ImageInfoValue, PaletteColorComponent};
use crate::raster::{DynamicImage, Mode};

mod color_input;
pub(crate) mod floodfill;
mod line_joint;
#[doc(hidden)]
pub use floodfill::{
    FloodFillAccess, FloodFillError, PreparedFloodFill, execute_floodfill, prepare_floodfill,
    prepare_floodfill_with_execution_route,
};
#[doc(hidden)]
pub use line_joint::DrawCurveJointPlan;

use color_input::{is_double_band_draw_mode, is_single_band_draw_mode};

type DrawColor = (u8, u8, u8, u8);
type ShapeInks = (Option<DrawColor>, Option<DrawColor>);

pub(crate) fn validate_rounded_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Result<(), PilError> {
    if x1 < x0 {
        return Err(PilError::ValueError(
            "x1 must be greater than or equal to x0".to_owned(),
        ));
    }
    if y1 < y0 {
        return Err(PilError::ValueError(
            "y1 must be greater than or equal to y0".to_owned(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn validate_draw_mode_pair(requested: Mode, actual: Mode) -> Result<(), PilError> {
    if requested != actual && !(requested == Mode::ImageRgba8 && actual == Mode::ImageRgb8) {
        return Err(PilError::ValueError("mode mismatch".to_owned()));
    }
    Ok(())
}

/// Packs Pillow's logical LAB ink into the raster's biased a/b byte lanes.
// VERIFY: source=reviewed@2026-11-26; parity=pass@draw-rerun-3; benchmark=pending
pub(crate) fn lab_storage_ink((l, a, b, alpha): DrawColor) -> DrawColor {
    (l, a.wrapping_add(128), b.wrapping_add(128), alpha)
}

// VERIFY: source=reviewed@2026-11-26; parity=pass@draw-rerun-3; benchmark=pending
fn encode_lab_draw_inks(operation: &mut crate::pipeline::PipelineOp) {
    use crate::pipeline::PipelineOp;

    let encode_optional = |ink: &mut Option<DrawColor>| {
        if let Some(ink) = ink {
            *ink = lab_storage_ink(*ink);
        }
    };
    match operation {
        PipelineOp::DrawLine { fill, .. } | PipelineOp::DrawPoint { fill, .. } => {
            *fill = lab_storage_ink(*fill);
        }
        PipelineOp::DrawRectangle { fill, outline, .. }
        | PipelineOp::DrawRoundedRect { fill, outline, .. }
        | PipelineOp::DrawEllipse { fill, outline, .. }
        | PipelineOp::DrawCircle { fill, outline, .. }
        | PipelineOp::DrawPolygon { fill, outline, .. }
        | PipelineOp::DrawChord { fill, outline, .. }
        | PipelineOp::DrawPieslice { fill, outline, .. } => {
            encode_optional(fill);
            encode_optional(outline);
        }
        PipelineOp::DrawArc { fill, .. } => encode_optional(fill),
        _ => {}
    }
}

/// Native Python value passed from Draw's resolved ink to a font mask.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawTextFillValue {
    /// Integer ink used by byte and integer drawing contexts.
    Integer(i64),
    /// Float ink whose bit pattern came from Pillow's packed four-byte ink.
    Float(f32),
}

/// Drawing context for Pillow-style image mutation.
///
/// This is the Rust equivalent of `ImageDraw.Draw(image)`. Methods queue or
/// apply drawing operations and [`Draw::image_clone`] returns the updated image
/// with the original mode restored where possible.
#[derive(Debug)]
pub struct Draw {
    image: Image,
    /// Explicit backend pin carried by a source that was materialized on entry.
    pinned_backend: Option<Backend>,
    /// Backend and architecture captured when the drawing operation is created.
    execution_route: Option<(Option<Backend>, ExecutionContext)>,
    /// Original image mode used to restore the public image on `image_clone()`.
    orig_mode: Option<Mode>,
    /// Requested drawing mode, which may differ from `orig_mode` for Pillow's
    /// RGBA-on-RGB alpha-compositing context.
    draw_mode: Option<Mode>,
    /// Palette entries reserved by wrapper metadata during P color allocation.
    palette_reserved_indices: Vec<u32>,
    /// ImagePalette-style tuple keys retained after palette lookup, including
    /// keys whose byte conversion returned an error.
    palette_color_cache: Vec<(Vec<PaletteColorComponent>, u8)>,
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn image_with_draw_output(source: &Image, output: DynamicImage) -> Image {
    let mut image = Image::from_dynamic(output);
    if let Image::Loaded(data) = &mut image {
        data.palette = source.palette();
        data.palette_alpha = source.palette_alpha();
        data.source_format = source.source_format();
        data.info = source.image_info();
        data.exif = source.exif_metadata();
        data.compatibility_icc_profile = source
            .compatibility_icc_profile()
            .map(std::sync::Arc::from);
    }
    image
}

/// Host-neutral coordinate input for ImageDraw point-based primitives.
#[derive(Debug, Clone)]
pub enum DrawPointsInput {
    /// Flat `x0, y0, x1, y1, ...` values.
    Flat(Vec<i32>),
    /// Nested `(x, y)` point values.
    Nested(Vec<Vec<i32>>),
    /// Pillow-flattened coordinates retained until operation validation.
    PillowCoordinates(Vec<f64>),
    /// A list/tuple sequence whose elements are not supported coordinates.
    InvalidSequence,
    /// A value that could not be represented as either supported sequence.
    Invalid,
}

/// Host-neutral center input for `ImageDraw.circle`.
#[derive(Debug, Clone)]
pub enum DrawCircleCenterInput {
    /// A sequence whose first two values are the center coordinates.
    Values(Vec<f64>),
    /// An integer is accepted by the host boundary but has no subscriptable
    /// center, matching Pillow's direct `xy[0]` diagnostic.
    Integer,
    /// Text reaches Pillow's arithmetic path after indexing the first
    /// character, so preserve its type-specific subtraction diagnostic.
    Text,
    /// A mapping is indexed by integer zero before Pillow performs arithmetic;
    /// an empty mapping therefore raises `KeyError(0)`.
    Mapping,
    /// A value that could not be represented as a numeric sequence.
    Invalid,
}

/// Host-neutral coordinate input for ImageDraw rectangle-like primitives.
#[derive(Debug, Clone)]
pub enum DrawBoxInput {
    /// Flat `x0, y0, x1, y1` values.
    Flat(Vec<i32>),
    /// Nested `((x0, y0), (x1, y1))` values.
    Nested(Vec<Vec<i32>>),
    /// Pillow-flattened coordinates, retained as doubles until ordering checks.
    PillowCoordinates(Vec<f64>),
    /// A value that could not be represented as a supported sequence.
    Invalid,
}

fn pillow_path_coordinate_to_i32(value: f64) -> i32 {
    // TODO(pillow-rs#3ptb): Pillow's C double-to-int cast is undefined for
    // non-finite or out-of-range coordinates; Rust saturates those casts.
    // Resolve the observed platform output in the focused CPU parity pass.
    value as i32
}

/// Host-neutral color input for ImageDraw operations.
#[derive(Debug, Clone)]
pub enum DrawColorInput {
    /// No fill or outline was supplied.
    None,
    /// A Pillow color name or hexadecimal color string.
    String(String),
    /// An integer color value.
    Integer(i64),
    /// An arbitrary-size scalar Python integer, retained until the drawing
    /// mode decides whether Pillow parses it as a long long or a float.
    WideInteger(PaletteColorComponent),
    /// A floating-point color value, used by `F` mode.
    Float(f64),
    /// A component sequence supplied by a Rust caller.
    Components(Vec<i64>),
    /// Tuple-like integer components, retained because P mode resolves colors
    /// through its palette.
    TupleComponents(Vec<i64>),
    /// Tuple-like components whose values are all floating-point numbers.
    TupleFloatComponents(Vec<f64>),
    /// Tuple-like components mixing integer and floating-point values.
    TupleMixedComponents(Vec<PaletteColorComponent>),
    /// Integer tuple with at least one component outside i64.
    ///
    /// Retained until the mode selects long-long, C-int, float, or palette-key
    /// handling for each component.
    TupleComponentsWithWideInteger(Vec<PaletteColorComponent>),
    /// Python list components, which do not trigger P mode palette allocation.
    ListComponents(Vec<i64>),
    /// A Python tuple whose values could not be represented as integer components.
    InvalidTuple,
    /// A Python list whose values could not be represented as integer components.
    InvalidList,
    /// A value that is not a supported color form.
    Invalid,
}

/// Normalize Pillow's optional draw width at the core boundary.
// VERIFY: source=reviewed@2026-11-15; parity=pass@migration-parity-91ca2fee143d41f9bb05c30d69df2a3a; benchmark=pending
pub fn normalize_draw_width(width: Option<u32>) -> u32 {
    // An omitted width defaults to one, but an explicit zero is preserved so
    // each operation can apply Pillow's own zero-width behavior.
    width.unwrap_or(1)
}

/// Normalizes a flat or nested ImageDraw bounding box.
pub fn normalize_draw_box(input: DrawBoxInput) -> Result<(i32, i32, i32, i32), PilError> {
    let error = || PilError::TypeError("coordinate list must contain exactly 2 coordinates".into());
    match input {
        DrawBoxInput::PillowCoordinates(values) if values.len() == 4 => {
            if values[2] < values[0] {
                return Err(PilError::ValueError(
                    "x1 must be greater than or equal to x0".into(),
                ));
            }
            if values[3] < values[1] {
                return Err(PilError::ValueError(
                    "y1 must be greater than or equal to y0".into(),
                ));
            }
            Ok((
                pillow_path_coordinate_to_i32(values[0]),
                pillow_path_coordinate_to_i32(values[1]),
                pillow_path_coordinate_to_i32(values[2]),
                pillow_path_coordinate_to_i32(values[3]),
            ))
        }
        DrawBoxInput::PillowCoordinates(_) => Err(error()),
        DrawBoxInput::Flat(values) if values.len() == 4 => {
            Ok((values[0], values[1], values[2], values[3]))
        }
        DrawBoxInput::Nested(values)
            if values.len() == 2 && values.iter().all(|point| point.len() == 2) =>
        {
            Ok((values[0][0], values[0][1], values[1][0], values[1][1]))
        }
        // Pillow's nested coordinate parser reports a malformed point as a
        // value error, while a flat sequence with the wrong number of values
        // keeps the generic coordinate-list type error.
        DrawBoxInput::Nested(values)
            if values.len() == 2 && values.iter().any(|point| point.len() != 2) =>
        {
            Err(PilError::ValueError("incorrect coordinate type".into()))
        }
        // Pillow's three-value flat parser reports an arity mismatch as a
        // value error; other flat forms and nested sequences retain the
        // generic type diagnostic used by its coordinate unpacker.
        DrawBoxInput::Flat(values) if values.len() == 3 => {
            Err(PilError::ValueError("wrong number of coordinates".into()))
        }
        DrawBoxInput::Flat(_) | DrawBoxInput::Nested(_) | DrawBoxInput::Invalid => Err(error()),
    }
}

/// Normalizes the rounded-rectangle box after Pillow groups flat coordinates
/// into pairs, preserving its pair-unpacking diagnostic.
pub fn normalize_rounded_rectangle_box(
    input: DrawBoxInput,
) -> Result<(i32, i32, i32, i32), PilError> {
    if matches!(&input, DrawBoxInput::Flat(values) if values.len() == 2)
        || matches!(&input, DrawBoxInput::PillowCoordinates(values) if values.len() == 2)
    {
        return Err(PilError::ValueError(
            "not enough values to unpack (expected 2, got 1)".into(),
        ));
    }
    normalize_draw_box(input)
}

fn normalize_draw_points(
    input: DrawPointsInput,
    allow_short: bool,
) -> Result<Vec<(i32, i32)>, PilError> {
    // Pillow's _imaging.c coordinate parser distinguishes an odd flat list
    // ("wrong number of coordinates") from a malformed nested point
    // ("incorrect coordinate type"); preserve that public split here.
    let too_few =
        || PilError::TypeError("coordinate list must contain at least 2 coordinates".into());
    let invalid_input = || PilError::TypeError("argument must be sequence".into());
    let wrong_number = || PilError::ValueError("wrong number of coordinates".into());
    let wrong_point = || PilError::ValueError("incorrect coordinate type".into());
    match input {
        DrawPointsInput::Flat(values) => {
            if values.len() % 2 != 0 {
                return Err(wrong_number());
            }
            if allow_short && values.len() < 4 {
                return Ok(Vec::new());
            }
            if values.len() < 4 {
                return Err(too_few());
            }
            Ok(values
                .chunks_exact(2)
                .map(|point| (point[0], point[1]))
                .collect())
        }
        DrawPointsInput::PillowCoordinates(values) => {
            if values.len() % 2 != 0 {
                return Err(wrong_number());
            }
            if allow_short && values.len() < 4 {
                return Ok(Vec::new());
            }
            if values.len() < 4 {
                return Err(too_few());
            }
            Ok(values
                .chunks_exact(2)
                .map(|point| {
                    (
                        pillow_path_coordinate_to_i32(point[0]),
                        pillow_path_coordinate_to_i32(point[1]),
                    )
                })
                .collect())
        }
        DrawPointsInput::Nested(values) => {
            if values.iter().any(|point| point.len() != 2) {
                return Err(wrong_point());
            }
            if values.len() < 2 {
                if allow_short {
                    return Ok(Vec::new());
                }
                return Err(too_few());
            }
            Ok(values
                .into_iter()
                .map(|point| (point[0], point[1]))
                .collect())
        }
        DrawPointsInput::InvalidSequence => Err(wrong_point()),
        DrawPointsInput::Invalid => Err(invalid_input()),
    }
}

fn normalize_draw_points_f64(
    input: DrawPointsInput,
    allow_short: bool,
) -> Result<Vec<(f64, f64)>, PilError> {
    let too_few =
        || PilError::TypeError("coordinate list must contain at least 2 coordinates".into());
    let invalid_input = || PilError::TypeError("argument must be sequence".into());
    let wrong_number = || PilError::ValueError("wrong number of coordinates".into());
    let wrong_point = || PilError::ValueError("incorrect coordinate type".into());
    match input {
        DrawPointsInput::Flat(values) => {
            if values.len() % 2 != 0 {
                return Err(wrong_number());
            }
            if allow_short && values.len() < 4 {
                return Ok(Vec::new());
            }
            if values.len() < 4 {
                return Err(too_few());
            }
            Ok(values
                .chunks_exact(2)
                .map(|point| (f64::from(point[0]), f64::from(point[1])))
                .collect())
        }
        DrawPointsInput::PillowCoordinates(values) => {
            if values.len() % 2 != 0 {
                return Err(wrong_number());
            }
            if allow_short && values.len() < 4 {
                return Ok(Vec::new());
            }
            if values.len() < 4 {
                return Err(too_few());
            }
            Ok(values
                .chunks_exact(2)
                .map(|point| (point[0], point[1]))
                .collect())
        }
        DrawPointsInput::Nested(values) => {
            if values.iter().any(|point| point.len() != 2) {
                return Err(wrong_point());
            }
            if values.len() < 2 {
                if allow_short {
                    return Ok(Vec::new());
                }
                return Err(too_few());
            }
            Ok(values
                .into_iter()
                .map(|point| (f64::from(point[0]), f64::from(point[1])))
                .collect())
        }
        DrawPointsInput::InvalidSequence => Err(wrong_point()),
        DrawPointsInput::Invalid => Err(invalid_input()),
    }
}

fn normalize_draw_point_input(input: DrawPointsInput) -> Result<Vec<(i32, i32)>, PilError> {
    let invalid_input = || PilError::TypeError("argument must be sequence".into());
    let wrong_number = || PilError::ValueError("wrong number of coordinates".into());
    let wrong_point = || PilError::ValueError("incorrect coordinate type".into());
    match input {
        DrawPointsInput::Flat(values) => {
            if values.is_empty() {
                return Ok(Vec::new());
            }
            if values.len() % 2 != 0 {
                return Err(wrong_number());
            }
            Ok(values
                .chunks_exact(2)
                .map(|point| (point[0], point[1]))
                .collect())
        }
        DrawPointsInput::PillowCoordinates(values) => {
            if values.is_empty() {
                return Ok(Vec::new());
            }
            if values.len() % 2 != 0 {
                return Err(wrong_number());
            }
            Ok(values
                .chunks_exact(2)
                .map(|point| {
                    (
                        pillow_path_coordinate_to_i32(point[0]),
                        pillow_path_coordinate_to_i32(point[1]),
                    )
                })
                .collect())
        }
        DrawPointsInput::Nested(values) => {
            if values.iter().any(|point| point.len() != 2) {
                return Err(wrong_point());
            }
            Ok(values
                .into_iter()
                .map(|point| (point[0], point[1]))
                .collect())
        }
        DrawPointsInput::InvalidSequence => Err(wrong_point()),
        DrawPointsInput::Invalid => Err(invalid_input()),
    }
}

/// Normalizes the center accepted by Pillow's circle wrapper.
pub fn normalize_draw_circle_center(input: DrawCircleCenterInput) -> Result<(f64, f64), PilError> {
    match input {
        DrawCircleCenterInput::Values(values) if values.len() >= 2 => Ok((values[0], values[1])),
        // Pillow's circle wrapper indexes the first two sequence elements
        // directly; a short numeric sequence therefore raises IndexError
        // rather than the TypeError used by its other coordinate parsers.
        DrawCircleCenterInput::Values(_) => {
            Err(PilError::IndexError("tuple index out of range".into()))
        }
        DrawCircleCenterInput::Integer => Err(PilError::TypeError(
            "'int' object is not subscriptable".into(),
        )),
        DrawCircleCenterInput::Text => Err(PilError::TypeError(
            "unsupported operand type(s) for -: 'str' and 'int'".into(),
        )),
        DrawCircleCenterInput::Mapping => Err(PilError::KeyErrorInt(0)),
        DrawCircleCenterInput::Invalid => Err(PilError::TypeError(
            "'NoneType' object is not subscriptable".into(),
        )),
    }
}

/// Host-neutral `ImageDraw.regular_polygon` bounding-circle input.
#[derive(Debug, Clone, Copy)]
pub enum RegularPolygonCircle {
    /// `(x, y, radius)` form.
    Flat(f64, f64, f64),
    /// `((x, y), radius)` form.
    Nested(f64, f64, f64),
    /// A value that was not one of the accepted forms.
    Invalid,
}

/// Host-neutral side-count input for `ImageDraw.regular_polygon`.
#[derive(Debug, Clone, Copy)]
pub enum RegularPolygonSides {
    /// The integer supplied by the caller.
    Value(i64),
    /// A non-integer value.
    Invalid,
}

impl Draw {
    /// Creates a drawing context for `image`.
    ///
    /// `explicit_mode` may select Pillow's RGBA drawing context over an RGB image.
    /// An invalid explicit mode is reported by `validate_mode` and by the first
    /// mode-sensitive drawing operation.
    // Direct Rust construction is intentionally infallible; callers can invoke
    // validate_mode explicitly, while mode-sensitive operations validate the
    // stored context when they prepare or queue work.
    // TODO(pillow-rs#3ptb): verify direct Rust validation timing, no-op paths,
    // and RGBA-context-over-RGB output against the frozen API cases.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn new(image: Image, explicit_mode: Option<Mode>) -> Self {
        Self::new_with_execution_route(image, explicit_mode, None, None)
    }

    /// Creates a drawing context with the caller's previously captured route
    /// and any explicit backend pin from the source image.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn new_with_execution_route(
        image: Image,
        explicit_mode: Option<Mode>,
        execution_route: Option<(Option<Backend>, ExecutionContext)>,
        pinned_backend: Option<Backend>,
    ) -> Self {
        // Keep Draw construction lazy and infallible. If the source mode is
        // unresolved, operations retry through effective_mode() and propagate
        // the error instead of selecting an invented default.
        let original_mode = image.mode_identity().ok();
        let draw_mode = explicit_mode.or(original_mode);
        let palette_reserved_indices =
            if original_mode == Some(Mode::ImagePalette8) && image.has_attached_palette() {
                image
                    .compatibility_info()
                    .into_iter()
                    .filter_map(|(name, value)| {
                        if !matches!(name.as_str(), "background" | "transparency") {
                            return None;
                        }
                        match value {
                            ImageInfoValue::Integer(index) => {
                                u32::try_from(index).ok().filter(|index| *index < 256)
                            }
                            _ => None,
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
        Draw {
            image,
            pinned_backend,
            execution_route,
            orig_mode: original_mode,
            draw_mode,
            palette_reserved_indices,
            palette_color_cache: Vec::new(),
        }
    }

    /// Supplies metadata indices that a P palette allocator must not reuse.
    ///
    /// Python's `Image.info` is wrapper-owned and can be mutated after the
    /// Rust image was created, so the binding refreshes these values before
    /// each drawing operation that may resolve a palette color.
    #[doc(hidden)]
    pub fn set_palette_reserved_indices(&mut self, indices: &[u32]) {
        self.palette_reserved_indices.clear();
        self.palette_reserved_indices.extend_from_slice(indices);
    }

    /// Replaces the indexed palette after a Python-owned `ImagePalette`
    /// resolves a tuple color.
    #[doc(hidden)]
    pub fn set_palette_data(&mut self, data: &[u8], mode: &str) -> Result<(), PilError> {
        self.palette_color_cache.clear();
        self.image.replace_indexed_palette_from_draw(data, mode)
    }

    /// Appends a primitive while keeping this drawing context's route attached.
    // TODO(pillow-rs#3ptb): verify queued Draw selection/fallback receipts and
    // explicit pin retention across the frozen CPU mode/architecture matrix.
    // VERIFY: source=reviewed@2026-11-26; parity=pass@draw-rerun-3; benchmark=pending
    pub(super) fn queue_draw_op(&mut self, operation: crate::pipeline::PipelineOp) {
        let mut operation = operation;
        if self.draw_mode == Some(Mode::ImageLab8) {
            encode_lab_draw_inks(&mut operation);
        }
        let mut image = Image::push_op(&self.image, operation);
        if let Some(backend) = self.pinned_backend {
            image = image.use_backend(backend);
        }
        self.image = match self.execution_route {
            Some((_, context)) => image.with_execution_context(context),
            None => image,
        };
    }

    /// Resolves eager drawing through CPU while preserving SIMD's architecture request.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub(crate) fn cpu_execution_context(
        &self,
    ) -> Result<(Option<Backend>, ExecutionContext), PilError> {
        self.execution_route
            .map_or_else(|| self.image.cpu_arch_execution_route(), Ok)
    }

    /// Captures the backend and architecture selected for this Draw operation.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn execution_route(&self) -> Result<(Option<Backend>, ExecutionContext), PilError> {
        self.cpu_execution_context()
    }

    /// Replaces PA samples while keeping palette and source metadata attached.
    pub(super) fn replace_palette_alpha_output(
        &mut self,
        image: DynamicImage,
    ) -> Result<(), PilError> {
        if !matches!(&image, DynamicImage::ImagePaletteAlpha8(_)) {
            return Err(PilError::InternalError(
                "Draw PA strategy returned another raster mode".into(),
            ));
        }
        self.replace_draw_output(image);
        Ok(())
    }

    /// Replaces eagerly drawn pixels while retaining their Image metadata.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub(super) fn replace_draw_output(&mut self, image: DynamicImage) {
        self.image = image_with_draw_output(&self.image, image);
    }

    /// Validate Pillow's optional draw-mode override against the destination.
    ///
    /// RGB images may be drawn through an RGBA context for alpha blending. All
    /// other explicit modes must match the destination image mode exactly.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn validate_mode(&self) -> Result<(), PilError> {
        let Some(requested) = self.draw_mode else {
            return Ok(());
        };
        validate_draw_mode_pair(requested, self.actual_mode()?)
    }

    /// Return the effective PIL mode after validating an explicit override.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    fn effective_mode(&self) -> Result<Mode, PilError> {
        let actual = self.actual_mode()?;
        if let Some(requested) = self.draw_mode {
            validate_draw_mode_pair(requested, actual)?;
            Ok(requested)
        } else {
            Ok(actual)
        }
    }

    /// Return the Draw-owned mode snapshot, resolving lazy mode only if needed.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    fn actual_mode(&self) -> Result<Mode, PilError> {
        match self.orig_mode {
            Some(mode) => Ok(mode),
            None => self.image.mode_identity(),
        }
    }

    /// Return the resolved drawing-context mode for host callback strategies.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn draw_mode_identity(&self) -> Result<Mode, PilError> {
        self.effective_mode()
    }

    /// Validate the drawing mode and report the RGB alpha-blend exception.
    // TODO(pillow-rs#3ptb): verify direct Rust validation order and
    // RGBA-context-over-RGB outputs across queued geometry entry points.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    fn alpha_blend_rgb(&self) -> Result<bool, PilError> {
        let Some(requested) = self.draw_mode else {
            return Ok(false);
        };
        let actual = self.actual_mode()?;
        validate_draw_mode_pair(requested, actual)?;
        Ok(requested == Mode::ImageRgba8 && actual == Mode::ImageRgb8)
    }

    /// Validate text options that are independent of rendered glyph data.
    // VERIFY: source=reviewed@2026-11-26; parity=pass@draw-rerun-3; benchmark=pending
    pub fn validate_text_options(
        &self,
        options: &crate::font::ImageFontTextOptions,
    ) -> Result<(), PilError> {
        if options.embedded_color
            && !matches!(self.effective_mode()?, Mode::ImageRgb8 | Mode::ImageRgba8)
        {
            return Err(PilError::ValueError(
                "Embedded color supported only in RGB and RGBA modes".into(),
            ));
        }
        Ok(())
    }

    /// Validates a bitmap fill and delegates the complete operation to core.
    pub fn bitmap_with_input(
        &mut self,
        x: i32,
        y: i32,
        bitmap: &Image,
        input: DrawColorInput,
    ) -> Result<(), PilError> {
        let fill = self.resolve_bitmap_fill_with_input(input)?;
        self.bitmap(x, y, bitmap, fill)
    }

    /// Validate and resolve a Bitmap fill before the wrapper parses `xy`.
    ///
    /// # Errors
    ///
    /// Returns the mode-specific fill error that Bitmap reports before
    /// coordinate or mask validation.
    pub fn resolve_bitmap_fill_with_input(
        &mut self,
        input: DrawColorInput,
    ) -> Result<Option<(u8, u8, u8, u8)>, PilError> {
        if matches!(input, DrawColorInput::None) {
            return Ok(None);
        }
        let mode = self.effective_mode()?;
        if let DrawColorInput::Components(values) | DrawColorInput::TupleComponents(values) = &input
        {
            if is_single_band_draw_mode(mode) && mode != Mode::ImagePalette8 && values.len() != 1 {
                if mode == Mode::ImageF32 {
                    return Err(PilError::TypeError(
                        "must be real number, not tuple".to_owned(),
                    ));
                }
                return Err(PilError::TypeError(
                    "color must be int or single-element tuple".to_owned(),
                ));
            }
            if is_double_band_draw_mode(mode) && !matches!(values.len(), 1 | 2) {
                return Err(PilError::TypeError(
                    "color must be int, or tuple of one or two elements".to_owned(),
                ));
            }
        }
        let color = self.resolve_draw_color_with_input(input)?;
        Ok(Some(color))
    }

    /// Returns the original Pillow mode of the drawing target.
    pub fn mode(&self) -> Option<Mode> {
        self.orig_mode
    }

    // TODO(pillow-rs#3ptb): verify omitted-ink defaults and CoreOnly rejection
    // across direct Rust Draw shape callers, including typed-input error order.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    fn shape_inks(
        &self,
        fill: Option<(u8, u8, u8, u8)>,
        outline: Option<(u8, u8, u8, u8)>,
    ) -> Result<ShapeInks, PilError> {
        if fill.is_none() && outline.is_none() {
            if self.effective_mode()? == Mode::ImagePaletteAlpha8 {
                return Ok((None, Some((255, 255, 255, 255))));
            }
            // ImageDraw geometric primitives default to the context's outline
            // ink, not a filled interior.  Rectangle/ellipse/polygon and
            // their relatives therefore retain a one-pixel white outline on
            // RGB-family images when both color arguments are omitted.
            return Ok((None, self.default_shape_ink()?));
        }
        Ok((fill, outline))
    }

    /// Return the ink Pillow's experimental `Outline` API uses when both
    /// `fill` and `outline` are omitted.
    // TODO(pillow-rs#3ptb): verify the no-ink result for each Pillow mode and
    // explicit CoreOnly rejection through direct Rust shape calls.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    fn default_shape_ink(&self) -> Result<Option<(u8, u8, u8, u8)>, PilError> {
        let ink = match self.effective_mode()? {
            // ImageDraw._getink() starts an RGB-family outline with
            // draw_ink(-1), which resolves to an all-255 sample.
            Mode::ImageRgb8
            | Mode::ImageRgba8
            | Mode::ImageRgbx8
            | Mode::ImageRgbPremultiplied8
            | Mode::ImageLaPremultiplied8
            | Mode::ImageLab8
            | Mode::ImageLumaA8
            | Mode::ImagePaletteAlpha8
            | Mode::ImageCmyk8
            | Mode::ImageYCbCr8
            | Mode::ImageHsv8 => Some((255, 255, 255, 255)),
            // I/F contexts initialize their ink with draw_ink(1). These
            // tuples are the native little-endian representations carried by
            // the explicit-mode RGBA canvas used by this crate.
            Mode::ImageI32 => Some((1, 0, 0, 0)),
            // I;16* uses Pillow's draw_ink(-1) default. The native canvas
            // consumes the low two packed bytes as the full 65535 sample.
            Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
                Some((255, 255, 255, 255))
            }
            Mode::ImageF32 => Some((0, 0, 128, 63)),
            // NO_PILLOW_SUPPORT: these CoreOnly modes currently have no Draw
            // strategy, matching the operation-level ValueError contract.
            Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F => {
                return Err(PilError::ValueError("unsupported image mode".into()));
            }
            // Pillow's draw_ink(-1) is not a valid ink for these single-byte
            // and palette-indexed modes, so shape() remains a no-op.
            Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8 => None,
        };
        Ok(ink)
    }

    /// Returns the current drawn image with original mode semantics restored.
    ///
    /// The only public path that changes the stored mode during drawing is an
    /// explicit RGBA context over an RGB image; this method restores RGB.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn image_clone(&self) -> Result<Image, PilError> {
        let img = self.image.clone();
        if self.orig_mode != Some(Mode::ImageRgb8) || img.mode_identity()? == Mode::ImageRgb8 {
            return Ok(img);
        }

        // The RGBA draw context over RGB is the one public path whose backing
        // storage intentionally differs from the logical destination mode.
        let img_loaded = img.materialize()?;
        Ok(image_with_draw_output(
            &img,
            DynamicImage::ImageRgb8(img_loaded.to_rgb8()),
        ))
    }

    /// Consume the drawing context and return its current image graph.
    ///
    /// Unlike [`Draw::image_clone`], this does not materialize or apply the
    /// explicit RGBA-context-over-RGB restoration path.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub fn into_image(self) -> Image {
        self.image
    }
}

mod bitmap;
mod curves;
mod geometry;
mod primitives;
mod rounded_rectangle;
mod text;
mod text_lines;
mod text_mask;
pub use self::text::draw_text_bbox_font_mode;
pub use self::text::{DrawTextRouteCallbacks, DrawTextRouteCheck, draw_uses_direct_text_route};
pub use self::text_lines::{DrawTextLine, DrawTextLinesCallbacks, draw_text_lines_with_callbacks};
pub use self::text_mask::{
    DrawTextMaskCallbacks, DrawTextMaskPosition, draw_custom_font_mask_with_callbacks,
};
pub use rounded_rectangle::{
    RoundedRectangleBounds, RoundedRectangleColor, RoundedRectangleDrawStep,
    RoundedRectangleEarlyPath, RoundedRectangleOutlineBorder, RoundedRectangleOutlineCallbacks,
    RoundedRectanglePreparationCallbacks, RoundedRectanglePreparationError,
    RoundedRectanglePreparedGeometry, RoundedRectangleProgram, RoundedRectangleProgramCallbacks,
    RoundedRectangleProgramError, RoundedRectangleProgramResponse, RoundedRectangleProgramStep,
    prepare_rounded_rectangle_with_callbacks, rounded_rectangle_outline_bounds_with_callbacks,
};

pub use geometry::outline_curve_points;
pub(crate) use geometry::{
    DrawCanvas, blend_u8, bresenham_line, for_each_bresenham_point, for_each_polygon_fill_span,
    pil_blend, plot, round_two_decimals_to_i32, scanline_polygon_fill, wide_line_polygon_points,
    wide_line_polygon_points_signed,
};
