//! Pillow-compatible font loading and text rendering.
//!
//! TrueType loading, metadata, glyph rendering, advance, and kerning go
//! through the `_imagingft` adapter so this public module does not expose
//! FreeType-core helper APIs.

use crate::checked_dims::try_vec_with_capacity;
use crate::error::PilError;
use crate::image::Image;

/// A rendered grayscale mask with its `(x, y)` layout offset.
pub type FontMaskAndOffset = (u32, u32, Vec<u8>, (i32, i32));

/// A rendered grayscale mask with its full `(left, top, right, bottom)` bounds.
pub type FontMaskAndBounds = (u32, u32, Vec<u8>, (i32, i32, i32, i32));

/// Pillow-compatible text bounds in `(left, top, right, bottom)` order.
pub type FontTextBounds = (i32, i32, i32, i32);

/// Text advance and the bounds produced by the same glyph layout pass.
pub type FontLengthAndBounds = (f64, FontTextBounds);

/// Text size followed by its `(left, top)` offset.
pub type FontSizeAndOffset = ((i32, i32), (i32, i32));

mod default_aileron;
pub(crate) mod imagingft;
pub(crate) mod pilfont;
pub(crate) mod public_api;
pub(crate) mod text_layout;
mod text_layout_callbacks;
mod text_output;
mod text_value;
pub(crate) mod text_wrap;
pub use text_layout_callbacks::{
    ImageFontTextBoundsCallbacks, ImageFontTextPositionArithmetic, ImageFontTextPositionCallbacks,
    ImageFontTextPositionComparison,
};
pub(crate) use text_value::{FontText, FontTextRef, try_clone_string};

/// One positioned line produced by Pillow's multiline text layout.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct ImageFontTextLine<Text = String> {
    /// Horizontal line position before pixel-mask placement.
    pub x: f64,
    /// Vertical line position before pixel-mask placement.
    pub y: f64,
    /// Anchor passed to the font when rendering this line.
    pub anchor: String,
    /// Text content for this line, preserving host string codepoints.
    pub text: Text,
}

/// Word-wrapped text and any text that did not fit the requested height.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFontTextWrapResult {
    /// Lines accepted by the width and optional height constraints.
    pub lines: Vec<ImageFontTextInput>,
    /// Unconsumed source text, including any trailing whitespace.
    pub remaining: ImageFontTextInput,
    /// Number of source characters or bytes consumed by accepted lines.
    pub consumed: usize,
    /// Identity for retaining host-derived remainder values during scaling.
    pub wrap_id: u64,
}

/// Font-size strategy selected by `ImageText.Text.wrap`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageFontTextScaling {
    /// Reduce size until all input fits, stopping at `limit`.
    Shrink { limit: f64 },
    /// Increase size while all input fits, stopping at `limit`.
    Grow { limit: f64 },
}

/// The width comparison made by Pillow's `ImageText.Text` wrapping loop.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFontTextWrapWidthCheck {
    /// Test whether a candidate line is within the width.
    Fits,
    /// Test whether one word exceeds the width.
    Exceeds,
}

/// Host callbacks used by the Rust-owned ImageText wrapping state machine.
///
/// Implementations adapt font metrics, Python numeric comparisons, and
/// `font_variant()` calls. Tokenization, line formation, scaling policy, and
/// remainder selection stay in `pillow-rs`.
#[doc(hidden)]
pub trait ImageFontTextWrapCallbacks {
    /// Callback error type; host errors remain intact while core errors convert.
    type Error: From<PilError>;

    /// Measure a line and perform the requested width comparison.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn width_check(
        &mut self,
        text: &ImageFontTextInput,
        check: ImageFontTextWrapWidthCheck,
    ) -> Result<bool, Self::Error>;

    /// Evaluate the height condition for the candidate lines.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn height_fits(
        &mut self,
        lines: &[ImageFontTextInput],
        last_line: &ImageFontTextInput,
    ) -> Result<bool, Self::Error>;

    /// Materialize a source suffix after one complete wrap pass.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn capture_remaining_text(
        &mut self,
        _remaining: &ImageFontTextInput,
        _consumed: usize,
        _wrap_id: u64,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Apply Python's truth test to the source suffix at the consumed offset.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn has_remaining_text(
        &mut self,
        remaining: &ImageFontTextInput,
        consumed: usize,
        wrap_id: u64,
    ) -> Result<bool, Self::Error>;

    /// Release host-derived state for a candidate that the core discarded.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn discard_remaining_text(&mut self, _wrap_id: u64) {}

    /// Compare the selected scaling value with Pillow's `"shrink"` string.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn scaling_is_shrink(&mut self) -> Result<bool, Self::Error>;

    /// Return `ceil(font.size)` for shrink or `floor(font.size)` for grow.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn initial_size(&mut self, round_up: bool) -> Result<i64, Self::Error>;

    /// Evaluate `size == max(limit, 1)` for shrink.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn shrink_limit_reached(&mut self, size: i64) -> Result<bool, Self::Error>;

    /// Evaluate `size == limit` for grow.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn grow_limit_reached(&mut self, size: i64) -> Result<bool, Self::Error>;

    /// Create the candidate font variant at `size`.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn font_variant(&mut self, size: i64) -> Result<(), Self::Error>;

    /// Apply Pillow's final grow-size variant only when it differs from current.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn restore_font(&mut self, size: i64) -> Result<(), Self::Error>;

    /// Preserve the host failure when growth exits before assigning `last_wrap`.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn missing_grow_wrap(&mut self) -> Result<(), Self::Error> {
        Err(PilError::InternalError("text scaling produced no prior wrap".into()).into())
    }
}

/// Pillow `FreeTypeFont`-compatible handle backed by the pure-Rust FreeType path.
pub struct FreeTypeFont {
    engine: imagingft::FontEngine,
}

/// Optional Pillow `ImageFont.truetype()` constructor arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageFontLoadOptions {
    /// Pillow `index` argument, selecting a face from a collection.
    pub index: Option<usize>,
    /// Pillow `encoding` argument. The Rust core maps recognized FreeType
    /// encoding tags to the requested charmap and preserves Pillow's default
    /// fallback for unknown tags.
    pub encoding: Option<String>,
    /// Pillow `layout_engine` argument. In the no-raqm oracle configuration,
    /// Pillow accepts this and falls back to BASIC layout.
    pub layout_engine: Option<String>,
}

/// Host-neutral source supplied to `ImageFont.truetype`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFontSourceInput {
    /// Font bytes read by the host binding from a path or file-like object.
    Bytes(Vec<u8>),
    /// A value that was neither a supported path nor a readable stream.
    Invalid,
}

/// Host-neutral text input for Pillow's font methods.
///
/// Bindings classify host values as text, byte text, or invalid input. The
/// conversion to Pillow's byte-preserving text representation and error order
/// belong to the core so font-facing bindings share the same behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFontTextInput {
    /// Unicode text supplied by the host.
    Text(String),
    /// Python Unicode codepoints that Rust `String` cannot represent, such as
    /// a string containing an unpaired surrogate.
    #[doc(hidden)]
    TextCodepoints(Vec<u32>),
    /// Pillow byte text, interpreted as one Latin-1 code point per byte.
    Bytes(Vec<u8>),
    /// A host value that is neither text nor byte text.
    InvalidType,
}

/// Host-neutral input for Pillow's named-variation setter.
///
/// The binding only classifies the host object. Conversion to the byte name
/// and the invalid-type error remain in the core with the rest of the
/// variation behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFontVariationNameInput {
    /// A Unicode style name supplied by the host.
    Text(String),
    /// A byte-preserving style name supplied by the host.
    Bytes(Vec<u8>),
    /// A value without Pillow's string/bytes name contract.
    InvalidType(String),
}

/// Native face attributes shared by Pillow's font facade and fontdone.
///
/// The loader uses fontdone's generic memory-face entry point, so a
/// `FreeTypeFont` may represent CFF, Type 1, bitmap, or other supported
/// FreeType driver formats in addition to TrueType.  Keeping these capability
/// values in the Rust core prevents bindings from inferring them from a path
/// suffix or from the Python class name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageFontFaceInfo<'a> {
    /// Family name reported by the loaded face, if present.
    pub family: Option<&'a str>,
    /// Style name reported by the loaded face, if present.
    pub style: Option<&'a str>,
    /// Rounded pixel ascent for the active size.
    pub ascent: u32,
    /// Rounded pixel descent for the active size.
    pub descent: u32,
    /// Rounded pixel line height for the active size.
    pub height: u32,
    /// Horizontal pixels-per-em for the active size.
    pub x_ppem: u32,
    /// Vertical pixels-per-em for the active size.
    pub y_ppem: u32,
    /// Number of addressable glyphs reported by the face.
    pub glyphs: i64,
    /// Font-driver format reported by fontdone.
    pub format: &'static str,
    /// Whether the loaded face has scalable outlines.
    pub is_scalable: bool,
}

impl ImageFontVariationNameInput {
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn into_bytes(self) -> Result<Vec<u8>, PilError> {
        match self {
            Self::Text(name) => Ok(name.into_bytes()),
            Self::Bytes(name) => Ok(name),
            Self::InvalidType(type_name) => Err(PilError::AttributeError(format!(
                "'{type_name}' object has no attribute 'encode'"
            ))),
        }
    }
}

/// One Pillow `FreeTypeFont.get_variation_axes()` axis record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFontVariationAxis {
    /// Minimum design coordinate as Pillow reports it.
    pub minimum: i32,
    /// Default design coordinate as Pillow reports it.
    pub default: i32,
    /// Maximum design coordinate as Pillow reports it.
    pub maximum: i32,
    /// Axis name bytes after Pillow's null-byte cleanup, when the font names it.
    pub name: Option<Vec<u8>>,
}

/// A Pillow-compatible scalar from a font bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageFontBBoxValue {
    /// An integral coordinate is exposed as an integer.
    Integer(i64),
    /// A non-integral coordinate remains a floating-point value.
    Float(f64),
}

/// Normalizes font bounding-box coordinates to Pillow's scalar types.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn normalize_font_bbox(bbox: (f64, f64, f64, f64)) -> [ImageFontBBoxValue; 4] {
    [bbox.0, bbox.1, bbox.2, bbox.3].map(|value| {
        if value.fract() == 0.0 {
            ImageFontBBoxValue::Integer(value as i64)
        } else {
            ImageFontBBoxValue::Float(value)
        }
    })
}

/// Normalize Pillow's public layout-engine selector for the no-raqm build.
///
/// Pillow accepts BASIC, RAQM, and invalid values here. This build exposes
/// only the BASIC engine, so every selector maps to BASIC while the caller can
/// preserve the RAQM compatibility warning for the Python API.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn normalize_layout_engine(value: Option<i64>) -> (&'static str, bool) {
    ("BASIC", value == Some(1))
}

/// Optional Pillow `FreeTypeFont` text-layout/render arguments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageFontTextOptions {
    /// Pillow `mode` argument. BASIC layout ignores most values, but `RGBA`
    /// requests an RGBA mask from `getmask/getmask2`.
    /// Python bindings translate Pillow spellings to this typed raster identity
    /// before entering the core.
    pub mode: Option<crate::raster::Mode>,
    /// Pillow `ImageDraw`'s embedded-color request.
    ///
    /// The flag is kept in the core option record so the binding does not
    /// decide how a color glyph is loaded or represented.  A color mask is
    /// used for an un-stroked render; Pillow intentionally falls back to a
    /// monochrome mask while rendering a stroke.
    pub embedded_color: bool,
    /// Pillow `direction` argument. Requires libraqm in Pillow.
    pub direction: Option<String>,
    /// Pillow OpenType feature list. Requires libraqm in Pillow.
    pub features: Option<Vec<String>>,
    /// Whether the host supplied an unrepresentable feature-list value.
    /// Validation of the resulting layout error remains in the core.
    pub features_invalid: bool,
    /// Pillow language tag. Requires libraqm in Pillow.
    pub language: Option<String>,
    /// Pillow text stroke width in pixels.
    pub stroke_width: f32,
    /// ImageDraw ink used for the outline pass, when it differs from the fill.
    pub stroke_fill: Option<(u8, u8, u8, u8)>,
    /// Pillow's multiline text alignment mode.
    pub align: Option<String>,
    /// Pillow `getmask2(..., stroke_filled=True)` keyword.
    ///
    /// Pillow routes this through `FT_Glyph_StrokeBorder`; the Rust adapter
    /// keeps it explicit so the path cannot be silently treated as the default
    /// filled stroke.
    pub stroke_filled: bool,
    /// Pillow two-character anchor code.
    pub anchor: Option<String>,
    /// Whether the ImageDraw compatibility surface uses its legacy
    /// diagnostic for an anchor with the wrong length.
    pub anchor_invalid_length_error: bool,
    /// Pillow fractional rendering start.
    pub start: Option<(f64, f64)>,
    /// Whether the host supplied a value that is not a two-item start
    /// sequence. The public error is produced by the core renderer.
    pub start_invalid: bool,
    /// Pillow foreground ink for mask rendering. RGBA masks use the low three
    /// bytes as RGB; grayscale BASIC masks render coverage bytes independent
    /// of the value.
    pub ink: Option<i64>,
    /// Whether Pillow-compatible variadic `getmask2` arguments were supplied.
    /// The BASIC C path ignores them; this field preserves public signature
    /// coverage without moving argument interpretation into tests.
    pub has_args: bool,
    /// Whether Pillow-compatible extra `getmask2` keyword arguments were
    /// supplied. Unknown keywords are ignored by Pillow's public wrapper.
    pub has_kwargs: bool,
}

impl ImageFontTextOptions {
    /// Return whether this render should use an RGBA font mask.
    #[must_use]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn uses_color_mask(&self) -> bool {
        self.mode == Some(crate::raster::Mode::ImageRgba8)
            || (self.embedded_color && self.stroke_width == 0.0)
    }

    /// Return whether the optional layout arguments select Pillow's BASIC
    /// default behavior.
    #[must_use]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub(crate) fn uses_default_layout(&self) -> bool {
        self.mode.is_none()
            && self.direction.is_none()
            && self.features.is_none()
            && !self.features_invalid
            && self.language.is_none()
            && self.stroke_width == 0.0
            && self.anchor.is_none()
    }

    /// Return whether the optional mask arguments are all at their defaults.
    #[must_use]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub(crate) fn uses_default_mask(&self) -> bool {
        self.uses_default_mask_except_start() && self.start.is_none()
    }

    /// Return whether mask options are default apart from an explicit start.
    #[must_use]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub(crate) fn uses_default_mask_except_start(&self) -> bool {
        self.uses_default_layout()
            && !self.embedded_color
            && !self.start_invalid
            && self.ink.is_none_or(|ink| ink == 0)
    }
}

/// Wrap font-rendered mask bytes in the Pillow image representation.
///
/// Font rendering and mask-mode selection belong to the Rust core. Bindings
/// only translate the resulting [`Image`] into their host-language image
/// handle; they do not decide whether a render is an `L` or `RGBA` mask or
/// reconstruct the pixel storage themselves.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn mask_image(
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    options: &ImageFontTextOptions,
) -> Result<Image, PilError> {
    if options.uses_color_mask() {
        Image::frombytes(crate::raster::Mode::ImageRgba8, (width, height), &pixels)
    } else {
        Image::from_luma_mask(width, height, pixels)
    }
}

/// Optional Pillow `FreeTypeFont.font_variant()` override arguments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageFontVariantOptions {
    /// Replacement font bytes for Pillow's `font` argument.
    pub font_bytes: Option<Vec<u8>>,
    /// Replacement point size for Pillow's `size` argument.
    pub size: Option<f32>,
    /// Replacement face index for Pillow's `index` argument.
    pub index: Option<usize>,
    /// Pillow `encoding` argument. The Rust core maps recognized FreeType
    /// encoding tags to the requested charmap and preserves Pillow's default
    /// fallback for unknown tags.
    pub encoding: Option<String>,
    /// Pillow `layout_engine` argument. In the no-raqm oracle configuration,
    /// Pillow accepts this argument and falls back to BASIC layout.
    pub layout_engine: Option<String>,
}

/// Host-neutral input for Pillow's variation-axis list requirement.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageFontVariationAxesInput {
    /// A Python list converted to Rust axis values.
    Values(Vec<f32>),
    /// A value that was not a Python list of numeric axis values.
    Invalid,
}

/// Run a text operation with Pillow's effective drawing font.
///
/// `ImageDraw` resolves an omitted font to the embedded default font and
/// applies `font_size` only when no font was supplied. Keeping that policy
/// here lets every binding pass only an optional Rust font handle and the
/// requested size; neither binding needs to duplicate the default-font rule.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub(crate) fn with_text_font<T>(
    font: Option<&FreeTypeFont>,
    size: Option<f32>,
    operation: impl FnOnce(&FreeTypeFont) -> Result<T, PilError>,
) -> Result<T, PilError> {
    match (font, size) {
        (Some(font), _) => operation(font),
        (None, size) => {
            let default = FreeTypeFont::load_default(size.unwrap_or(10.0))?;
            operation(&default)
        }
    }
}

impl FreeTypeFont {
    /// Computes Pillow's multiline text bounding box.
    ///
    /// Line splitting, alignment, line advance, and bbox union are core font
    /// behavior so bindings only marshal the font and text options.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn multiline_textbbox(
        &self,
        xy: (i32, i32),
        text: &str,
        spacing: i32,
        align: &str,
        options: &ImageFontTextOptions,
    ) -> Result<(i32, i32, i32, i32), PilError> {
        self.multiline_textbbox_ref(xy, FontTextRef::String(text), spacing, align, options)
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn multiline_textbbox_ref(
        &self,
        xy: (i32, i32),
        text: FontTextRef<'_>,
        spacing: i32,
        align: &str,
        options: &ImageFontTextOptions,
    ) -> Result<(i32, i32, i32, i32), PilError> {
        if !text.contains('\n') {
            let bbox = self.getbbox_text_with_options(text, options)?;
            return Ok((
                xy.0 + bbox.0 as i32,
                xy.1 + bbox.1 as i32,
                xy.0 + bbox.2 as i32,
                xy.1 + bbox.3 as i32,
            ));
        }
        let lines = text.try_split('\n')?;

        // Pillow ImageText.Text::_split advances by the bottom of "A"'s
        // FreeType bbox, then unions each line's full bbox.
        let line_height = spacing + self.getbbox_with_options("A", options)?.3 as i32;
        let combine_basic_metrics = options.uses_default_layout() && !options.uses_color_mask();
        let combined_metrics = if combine_basic_metrics {
            let mut metrics = try_vec_with_capacity(lines.len())?;
            for line in &lines {
                metrics.push(imagingft::getlength_and_bbox_text(self, *line)?);
            }
            Some(metrics)
        } else {
            None
        };
        let mut widths = try_vec_with_capacity(lines.len())?;
        if let Some(metrics) = &combined_metrics {
            widths.extend(metrics.iter().map(|(width, _)| *width));
        } else {
            for line in &lines {
                widths.push(self.getlength_text_with_options(*line, options)?);
            }
        }
        let max_width = widths.iter().copied().fold(0.0_f64, f64::max);
        let x0 = xy.0 as f64;
        let y0 = xy.1 as f64;
        let mut left = f64::MAX;
        let mut top = f64::MAX;
        let mut right = f64::MIN;
        let mut bottom = f64::MIN;
        for (index, line) in lines.iter().enumerate() {
            let line_y = y0 + index as f64 * line_height as f64;
            let line_x = match align {
                "center" => x0 + (max_width - widths[index]) / 2.0,
                "right" => x0 + max_width - widths[index],
                _ => x0,
            };
            let bbox = if let Some(metrics) = &combined_metrics {
                let bbox = metrics[index].1;
                (bbox.0 as f32, bbox.1 as f32, bbox.2 as f32, bbox.3 as f32)
            } else {
                self.getbbox_text_with_options(*line, options)?
            };
            left = left.min(line_x + bbox.0 as f64);
            top = top.min(line_y + bbox.1 as f64);
            right = right.max(line_x + bbox.2 as f64);
            bottom = bottom.max(line_y + bbox.3 as f64);
        }
        Ok((left as i32, top as i32, right as i32, bottom as i32))
    }

    /// Computes a multiline text bounding box after applying Pillow's text
    /// input rules, including Latin-1 interpretation for byte text.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn multiline_textbbox_input(
        &self,
        xy: (i32, i32),
        text: ImageFontTextInput,
        spacing: i32,
        align: &str,
        options: &ImageFontTextOptions,
    ) -> Result<(i32, i32, i32, i32), PilError> {
        let text = text.into_font_text()?;
        self.multiline_textbbox_ref(xy, text.as_ref(), spacing, align, options)
    }

    /// Load a font face from bytes at the requested Pillow point size.
    ///
    /// Pillow calls this constructor `truetype`, but fontdone opens the bytes
    /// through its generic FreeType-compatible memory-face path.  Supported
    /// non-TrueType driver formats retain their native face metadata.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn from_bytes(data: Vec<u8>, size: f32) -> Result<Self, PilError> {
        imagingft::load_truetype(data, size)
    }

    /// Load a font face from bytes using Pillow constructor options.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn from_bytes_with_options(
        data: Vec<u8>,
        size: f32,
        options: &ImageFontLoadOptions,
    ) -> Result<Self, PilError> {
        imagingft::load_truetype_with_options(data, size, options)
    }

    /// Load a font from a host-marshaled source, preserving the public type
    /// error for values that are not paths or readable file-like objects.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn from_source(
        source: ImageFontSourceInput,
        size: f32,
        options: &ImageFontLoadOptions,
    ) -> Result<Self, PilError> {
        match source {
            ImageFontSourceInput::Bytes(data) => Self::from_bytes_with_options(data, size, options),
            ImageFontSourceInput::Invalid => Err(PilError::TypeError(
                "font must be a file path or file-like object".into(),
            )),
        }
    }

    /// Loads the same embedded Aileron Regular subset as Pillow 12.2.0.
    ///
    /// Pillow opens this subset with the BASIC layout engine. The regular
    /// TrueType constructor is used here so default fonts and caller-supplied
    /// fonts share the same pure-Rust `fontdone` pipeline.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn load_default(size: f32) -> Result<Self, PilError> {
        Self::from_bytes(default_aileron::decode(), size)
    }

    /// Return the requested Pillow point size for this FreeType font.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn font_size(&self) -> f32 {
        self.engine.size_pt
    }

    /// Return the original bytes used to open this font face.
    ///
    /// Host bindings retain these for Pillow's memory-backed `font_bytes`
    /// attribute. Variation and size changes do not modify the source bytes.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn source_bytes(&self) -> &[u8] {
        self.engine.font_bytes.as_slice()
    }

    /// Create a variant copy of this FreeType font, overriding the size when provided.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn font_variant(&self, size: Option<f32>) -> Result<Self, PilError> {
        imagingft::font_variant(self, size)
    }

    /// Create a variant copy of this FreeType font with Pillow-style overrides.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn font_variant_with_options(
        &self,
        options: &ImageFontVariantOptions,
    ) -> Result<Self, PilError> {
        imagingft::font_variant_with_options(self, options)
    }

    /// Return the non-negative text mask extent for Pillow-style text layout.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn text_bbox(&self, text: &str) -> Result<(u32, u32), PilError> {
        let bbox = imagingft::getbbox(self, text)?;
        let w = (bbox.2 - bbox.0).max(0) as u32;
        let h = (bbox.3 - bbox.1).max(0) as u32;
        Ok((w, h))
    }

    /// Return the non-negative text mask extent for a Python `bytes` text argument.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn text_bbox_bytes(&self, text: &[u8]) -> Result<(u32, u32), PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.text_bbox(&text)
    }

    /// Return the Pillow-compatible grayscale text mask.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getmask(&self, text: &str) -> Result<(u32, u32, Vec<u8>), PilError> {
        imagingft::getmask_text(self, FontTextRef::String(text))
    }

    /// Return the Pillow-compatible grayscale text mask for byte text.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getmask_bytes(&self, text: &[u8]) -> Result<(u32, u32, Vec<u8>), PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getmask(&text)
    }

    /// Return Pillow's public `getmask` result using optional render arguments.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getmask_with_options(
        &self,
        text: &str,
        options: &ImageFontTextOptions,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        self.getmask_text_with_options(FontTextRef::String(text), options)
    }

    /// Return Pillow's public `getmask` result for byte text using optional render arguments.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getmask_bytes_with_options(
        &self,
        text: &[u8],
        options: &ImageFontTextOptions,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getmask_text_with_options(FontTextRef::String(&text), options)
    }

    /// Return Pillow's public `(family, style)` font name tuple.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getname(&self) -> (Option<&str>, Option<&str>) {
        imagingft::getname_optional(self)
    }

    /// Return Pillow's raw public name tuple, preserving missing face names.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getname_optional(&self) -> (Option<&str>, Option<&str>) {
        self.getname()
    }

    /// Return Pillow's public ascent/descent metrics.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getmetrics(&self) -> (u32, u32) {
        imagingft::getmetrics(self)
    }

    /// Return Pillow's public text length in pixels.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getlength(&self, text: &str) -> Result<f64, PilError> {
        imagingft::getlength_text(self, FontTextRef::String(text))
    }

    /// Return Pillow native `_imagingft.Font.getlength()` 26.6 advance.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_getlength_26dot6(&self, text: &str) -> Result<i32, PilError> {
        imagingft::native_getlength_26dot6(self, text)
    }

    /// Return native `_imagingft.Font.getlength()` after host text classification.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_getlength_26dot6_input(&self, text: ImageFontTextInput) -> Result<i32, PilError> {
        let text = text.into_font_text()?;
        imagingft::native_getlength_26dot6_text(self, text.as_ref())
    }

    /// Return Pillow native `_imagingft.Font.getsize()` size and offset tuple.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_getsize(&self, text: &str) -> Result<FontSizeAndOffset, PilError> {
        imagingft::native_getsize(self, text)
    }

    /// Return native `_imagingft.Font.getsize()` after host text classification.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_getsize_input(
        &self,
        text: ImageFontTextInput,
    ) -> Result<FontSizeAndOffset, PilError> {
        let text = text.into_font_text()?;
        imagingft::native_getsize_text(self, text.as_ref())
    }

    /// Return Pillow native `_imagingft.Font.render()` mask and offset.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_render(
        &self,
        text: &str,
        options: &ImageFontTextOptions,
    ) -> Result<FontMaskAndOffset, PilError> {
        imagingft::native_render(self, text, options)
    }

    /// Return native render output after applying Pillow's text-input rules.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_render_input(
        &self,
        text: ImageFontTextInput,
        options: &ImageFontTextOptions,
    ) -> Result<FontMaskAndOffset, PilError> {
        let text = match text {
            ImageFontTextInput::InvalidType => {
                imagingft::validate_basic_layout_options(options)?;
                return Err(PilError::TypeError("expected string or bytes".into()));
            }
            text => text.into_font_text()?,
        };
        imagingft::native_render_text(self, text.as_ref(), options)
    }

    /// Return Pillow native `_imagingft.Font` public face attributes.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_face_attrs(&self) -> (Option<&str>, Option<&str>, u32, u32, u32, u32, u32, i64) {
        let info = self.native_face_info();
        (
            info.family,
            info.style,
            info.ascent,
            info.descent,
            info.height,
            info.x_ppem,
            info.y_ppem,
            info.glyphs,
        )
    }

    /// Return the active face capabilities reported by fontdone.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_face_info(&self) -> ImageFontFaceInfo<'_> {
        imagingft::native_face_info(self)
    }

    /// Return the active font-driver format reported by fontdone.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn font_format(&self) -> &'static str {
        self.native_face_info().format
    }

    /// Return whether the active face has scalable outlines.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn is_scalable(&self) -> bool {
        self.native_face_info().is_scalable
    }

    /// Return Pillow's public text length for a Python `bytes` text argument.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getlength_bytes(&self, text: &[u8]) -> Result<f64, PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getlength(&text)
    }

    /// Return Pillow's public text length using optional layout arguments.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn getlength_with_options(
        &self,
        text: &str,
        options: &ImageFontTextOptions,
    ) -> Result<f64, PilError> {
        self.getlength_text_with_options(FontTextRef::String(text), options)
    }

    /// Return Pillow's public text length for byte text using optional layout arguments.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getlength_bytes_with_options(
        &self,
        text: &[u8],
        options: &ImageFontTextOptions,
    ) -> Result<f64, PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getlength_text_with_options(FontTextRef::String(&text), options)
    }

    /// Return whether the font exposes variation axes.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn has_variations(&self) -> bool {
        imagingft::has_variations(self)
    }

    /// Return Pillow's public variation-axis records.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn get_variation_axes(&self) -> Result<Vec<ImageFontVariationAxis>, PilError> {
        imagingft::get_variation_axes(self)
    }

    /// Return Pillow's public named-variation style names.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn get_variation_names(&self) -> Result<Vec<Vec<u8>>, PilError> {
        imagingft::get_variation_names(self)
    }

    /// Set a named variation instance by Pillow-style name bytes.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn set_variation_by_name(&mut self, name: &[u8]) -> Result<(), PilError> {
        imagingft::set_variation_by_name(self, name)
    }

    /// Set a named variation instance after applying Pillow's host input rules.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn set_variation_by_name_input(
        &mut self,
        name: ImageFontVariationNameInput,
    ) -> Result<(), PilError> {
        let name = name.into_bytes()?;
        self.set_variation_by_name(&name)
    }

    /// Set variation design coordinates from Pillow-style user coordinates.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn set_variation_by_axes(&mut self, axes: &[f32]) -> Result<(), PilError> {
        imagingft::set_variation_by_axes(self, axes)
    }

    /// Return Pillow native `_imagingft.Font.getvaraxes()` records.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_getvaraxes(&self) -> Result<Vec<ImageFontVariationAxis>, PilError> {
        imagingft::native_getvaraxes(self)
    }

    /// Return Pillow native `_imagingft.Font.getvarnames()` records.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_getvarnames(&self) -> Result<Vec<Vec<u8>>, PilError> {
        imagingft::native_getvarnames(self)
    }

    /// Set Pillow native `_imagingft.Font` named instance index.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_setvarname(&mut self, instance_index: i64) -> Result<(), PilError> {
        imagingft::native_setvarname(self, instance_index)
    }

    /// Set Pillow native `_imagingft.Font` variation coordinates.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn native_setvaraxes(&mut self, axes: &[f32]) -> Result<(), PilError> {
        imagingft::native_setvaraxes(self, axes)
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn pillow_bytes_to_text(bytes: &[u8]) -> Result<String, PilError> {
    let non_ascii = bytes.iter().filter(|byte| **byte >= 0x80).count();
    let capacity = bytes
        .len()
        .checked_add(non_ascii)
        .ok_or_else(|| PilError::MemoryError("font byte text length overflows".into()))?;
    let mut text = String::new();
    text.try_reserve_exact(capacity)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for &byte in bytes {
        text.push(char::from(byte));
    }
    Ok(text)
}

/// Normalize a wrapped font bounding box using Pillow's `TransposedFont` rules.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn transposed_bbox(
    bbox: (i32, i32, i32, i32),
    orientation: Option<&str>,
) -> (i32, i32, i32, i32) {
    imagingft::transposed_bbox(bbox, orientation)
}

/// Validate whether Pillow defines text length for a transposed font.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn validate_transposed_length(orientation: Option<&str>) -> Result<(), PilError> {
    imagingft::validate_transposed_length(orientation)
}
