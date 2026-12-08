//! Prepared raw decoder layout and row handling for `Image.frombytes`.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::Mode;
use crate::raster::buffer::HiddenPixelLanes;
use std::borrow::Cow;

use super::{FromBytesMode, Image};
use crate::image::PaletteData;

#[path = "frombytes/layout.rs"]
mod layout;
#[path = "frombytes/transform.rs"]
mod transform;

use layout::{RawDecoderHiddenLane, RawDecoderTransform, raw_layout};
use transform::transform_row;

/// Validated raw decoder settings for one exact raster mode.
///
/// `rawmode` identifies the byte layout presented to the raw decoder. It does
/// not change the resulting [`Mode`]. Pillow's additional raw-layout aliases
/// are kept separate from the image mode selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawDecoderPlan {
    mode: Mode,
    input_bits: u8,
    bit_planes: u8,
    transform: RawDecoderTransform,
    hidden_lane: RawDecoderHiddenLane,
    stride: i32,
    orientation: i32,
}

impl RawDecoderPlan {
    /// Prepares Pillow's raw decoder for a target mode and optional raw layout.
    ///
    /// A supplied `rawmode` selects a mode-specific raw layout. Row stride and
    /// orientation are applied while decoding and never change the output mode.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn new(
        mode: Mode,
        rawmode: Option<&str>,
        stride: i32,
        orientation: i32,
    ) -> Result<Self, PilError> {
        validate_mode(mode)?;
        let native_rawmode = mode.pillow_name().or_else(|| mode.rust_name());
        let Some(native_rawmode) = native_rawmode else {
            return Err(PilError::ValueError("unrecognized image mode".into()));
        };
        let layout = raw_layout(mode, rawmode.unwrap_or(native_rawmode), native_rawmode)?;
        Ok(Self {
            mode,
            input_bits: layout.input_bits,
            bit_planes: layout.bit_planes,
            transform: layout.transform,
            hidden_lane: layout.hidden_lane,
            stride,
            orientation,
        })
    }

    /// Returns the exact output mode selected when this plan was prepared.
    #[must_use]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub const fn mode(self) -> Mode {
        self.mode
    }

    /// Decodes palette bytes with Pillow's `putpalette` entry-count rule.
    ///
    /// The raw-mode unpacker supplies the normalized samples; the palette
    /// model selects the target raster mode before this helper is called.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub(crate) fn decode_palette_data(
        mode: Mode,
        rawmode: &str,
        data: &[u8],
    ) -> Result<Vec<u8>, PilError> {
        let plan = Self::new(mode, Some(rawmode), 0, 1).map_err(|error| match error {
            PilError::ValueError(_) => PilError::ValueError("unrecognized raw mode".into()),
            other => other,
        })?;
        let input_bits = usize::from(plan.input_bits);
        let total_bits = data
            .len()
            .checked_mul(8)
            .ok_or_else(|| PilError::ValueError("invalid palette size".into()))?;
        let entry_count = total_bits.checked_div(input_bits).ok_or_else(|| {
            PilError::InternalError("raw palette decoder has zero bit width".into())
        })?;
        if entry_count > 256 {
            return Err(PilError::ValueError("invalid palette size".into()));
        }
        if entry_count == 0 {
            return Ok(Vec::new());
        }
        let width = u32::try_from(entry_count)
            .map_err(|_| PilError::ValueError("invalid palette size".into()))?;
        plan.decode((width, 1), data)?.tobytes()
    }

    /// Decodes an immutable input buffer using this prepared row layout.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub fn decode(self, size: (u32, u32), data: &[u8]) -> Result<Image, PilError> {
        self.decode_prepared(size, Cow::Borrowed(data))
    }

    /// Decodes an owned input buffer, preserving ownership when rows are tight.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn decode_owned(self, size: (u32, u32), data: Vec<u8>) -> Result<Image, PilError> {
        self.decode_prepared(size, Cow::Owned(data))
    }

    /// Decodes available rows into an existing image before reporting truncation.
    ///
    /// Pillow's instance `Image.frombytes` writes each complete raw row before
    /// it reports a short payload. This route preserves the destination's
    /// untouched rows and retained metadata while applying that partial write.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn decode_into(
        self,
        image: &mut Image,
        size: (u32, u32),
        data: &[u8],
    ) -> Result<(), PilError> {
        image.load()?;
        if image.mode_identity()? != self.mode || image.size()? != size {
            return Err(PilError::ValueError("images do not match".into()));
        }
        let (width, height) = size;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let _dimensions = CheckedDims::new(width, height, raw_bytes_per_pixel(self.mode))?;
        let (prepared, complete_rows) =
            self.prepare_available_rows(size, Cow::Borrowed(data), true)?;
        if complete_rows != 0 {
            let PreparedRawData { data, hidden_lanes } = prepared;
            let mut decoded = Image::frombytes_with_data(self.mode, (width, complete_rows), data)?;
            if let Some(lanes) = hidden_lanes {
                attach_raw_hidden_lanes(&mut decoded, lanes)?;
            }
            let destination_y = if self.orientation < 0 {
                height - complete_rows
            } else {
                0
            };
            image.copy_frombytes_rows(decoded, destination_y)?;
        }
        if complete_rows < height {
            return Err(PilError::ValueError("not enough image data".into()));
        }
        Ok(())
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn decode_prepared<'a>(
        self,
        (width, height): (u32, u32),
        data: Cow<'a, [u8]>,
    ) -> Result<Image, PilError> {
        let prepared = self.prepare_data((width, height), data)?;
        let mut image = Image::frombytes_with_data(self.mode, (width, height), prepared.data)?;
        if let Some(lanes) = prepared.hidden_lanes {
            attach_raw_hidden_lanes(&mut image, lanes)?;
        }
        Ok(image)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn prepare_data<'a>(
        self,
        (width, height): (u32, u32),
        data: Cow<'a, [u8]>,
    ) -> Result<PreparedRawData<'a>, PilError> {
        let (prepared, _) = self.prepare_available_rows((width, height), data, false)?;
        Ok(prepared)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn prepare_available_rows<'a>(
        self,
        (width, height): (u32, u32),
        data: Cow<'a, [u8]>,
        allow_partial: bool,
    ) -> Result<(PreparedRawData<'a>, u32), PilError> {
        if width == 0 || height == 0 {
            return Ok((
                PreparedRawData {
                    data,
                    hidden_lanes: None,
                },
                height,
            ));
        }
        let input_row_bytes = decoder_input_row_bytes(width, self.input_bits, self.bit_planes)?;
        let output_row_bytes = raw_row_bytes(self.mode, width)?;
        let stride = effective_stride(self.stride, input_row_bytes)?;
        let complete_rows = complete_input_rows(data.len(), input_row_bytes, stride, height);
        if !allow_partial && complete_rows < height {
            return Err(PilError::ValueError("not enough image data".into()));
        }
        if complete_rows == 0 {
            return Ok((
                PreparedRawData {
                    data,
                    hidden_lanes: None,
                },
                0,
            ));
        }
        let dimensions = CheckedDims::new(width, complete_rows, raw_bytes_per_pixel(self.mode))?;
        let packed_bytes = packed_image_bytes(output_row_bytes, complete_rows)?;
        let hidden_lanes =
            self.prepare_hidden_lanes(data.as_ref(), dimensions, input_row_bytes, stride)?;
        if input_row_bytes == output_row_bytes
            && stride == input_row_bytes
            && self.orientation >= 0
            && self.transform == RawDecoderTransform::Native
        {
            return Ok((
                PreparedRawData {
                    data: trim_data(data, packed_bytes),
                    hidden_lanes,
                },
                complete_rows,
            ));
        }
        let data = pack_rows(
            data.as_ref(),
            input_row_bytes,
            output_row_bytes,
            stride,
            dimensions,
            self.orientation,
            packed_bytes,
            self.transform,
        )?;
        Ok((
            PreparedRawData {
                data: Cow::Owned(data),
                hidden_lanes,
            },
            complete_rows,
        ))
    }

    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn prepare_hidden_lanes(
        self,
        data: &[u8],
        dimensions: CheckedDims,
        input_row_bytes: usize,
        stride: usize,
    ) -> Result<Option<HiddenPixelLanes>, PilError> {
        if self.hidden_lane == RawDecoderHiddenLane::Default {
            return Ok(None);
        }
        let width = dimensions.width as usize;
        let height = dimensions.height as usize;
        let pixel_count = dimensions.total_pixels();
        let mut lanes = Vec::new();
        lanes
            .try_reserve_exact(pixel_count)
            .map_err(|_| PilError::MemoryError("unable to allocate raw image lanes".into()))?;
        for output_row in 0..height {
            let input_row = if self.orientation < 0 {
                height - 1 - output_row
            } else {
                output_row
            };
            let row_start = input_row * stride;
            let row = &data[row_start..row_start + input_row_bytes];
            for x in 0..width {
                lanes.push(self.hidden_lane.value(row, width, x).ok_or_else(|| {
                    PilError::InternalError("raw hidden lane did not match its input row".into())
                })?);
            }
        }
        HiddenPixelLanes::per_pixel(1, pixel_count, lanes)
            .map(Some)
            .ok_or_else(|| PilError::InternalError("invalid raw hidden lane layout".into()))
    }
}

impl Image {
    /// Copies complete decoded raw rows into this image at the requested row.
    // TODO(pillow-rs#3ptb): verify instance frombytes row updates, truncated
    // payload partial writes, palette cache invalidation, and metadata retention
    // in the frozen CPU parity matrix.
    // VERIFY: source=reviewed@2026-12-07; allocation=pending; parity=pending; benchmark=pending
    fn copy_frombytes_rows(&mut self, decoded: Image, top: u32) -> Result<(), PilError> {
        let source = match &decoded {
            Image::Loaded(data) => data.image.as_ref(),
            Image::Paletted(data) => &data.indices,
            Image::Bytes { .. } | Image::Pipeline { .. } => {
                return Err(PilError::InternalError(
                    "frombytes rows were not materialized".into(),
                ));
            }
        };

        let destination_dimensions = self.size()?;
        if self.mode_identity()? != source.mode()
            || source.width() != destination_dimensions.0
            || top
                .checked_add(source.height())
                .is_none_or(|bottom| bottom > destination_dimensions.1)
        {
            return Err(PilError::ValueError("images do not match".into()));
        }

        let copied = match self {
            Image::Loaded(data) => {
                let image = crate::image::try_make_dynamic_image_mut(&mut data.image)?;
                data.known_zero_fill = false;
                image.copy_region_from(source, 0, top)
            }
            Image::Paletted(data) => {
                // Replacing indices invalidates any previously materialized
                // palette-color view, including when a later row copy fails.
                data.materialized = crate::image::materialization_cache();
                data.indices.copy_region_from(source, 0, top)
            }
            Image::Bytes { .. } | Image::Pipeline { .. } => {
                return Err(PilError::InternalError(
                    "frombytes destination was not materialized".into(),
                ));
            }
        };
        if !copied {
            return Err(PilError::ValueError("images do not match".into()));
        }
        Ok(())
    }

    /// Replaces pixels decoded by `frombytes` while retaining this image's
    /// Pillow-visible palette and source metadata.
    ///
    /// The decoded replacement must have the same mode and dimensions. This
    /// keeps `Image.frombytes`' instance route from dropping state owned by the
    /// existing image wrapper when it installs new raster storage.
    // TODO(pillow-rs#3ptb): verify palette, format, info, EXIF, ICC, decoder
    // faults, and allocation-fault retention through the public matrix.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn replace_frombytes_payload(&mut self, mut replacement: Image) -> Result<(), PilError> {
        if self.mode_identity()? != replacement.mode_identity()?
            || self.size()? != replacement.size()?
        {
            return Err(PilError::ValueError("images do not match".into()));
        }

        let palette_attached = self.has_attached_palette();
        let palette = self.try_palette()?;
        let palette_data = self.palette_data().cloned();
        let palette_alpha = self.palette_alpha();
        let source_format = self.source_format();
        let info = self.image_info();
        let exif = self.exif_metadata();
        let compatibility_icc_profile = self.compatibility_icc_profile_shared();

        match &mut replacement {
            Image::Loaded(data) => {
                data.palette = palette;
                data.palette_data = palette_data;
                data.palette_alpha = palette_alpha;
                data.source_format = source_format;
                data.info = info;
                data.exif = exif;
                data.compatibility_icc_profile = compatibility_icc_profile.clone();
            }
            Image::Paletted(data) => {
                data.palette_attached = palette_attached;
                data.palette = palette.unwrap_or_default();
                data.palette_data = palette_data.unwrap_or(PaletteData::Rgb);
                data.palette_alpha = palette_alpha.unwrap_or_default();
                data.source_format = source_format;
                data.info = info;
                data.exif = exif;
                data.compatibility_icc_profile = compatibility_icc_profile;
            }
            Image::Bytes { .. } | Image::Pipeline { .. } => {
                return Err(PilError::InternalError(
                    "frombytes replacement was not materialized".into(),
                ));
            }
        }

        *self = replacement;
        Ok(())
    }
}

impl RawDecoderHiddenLane {
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn value(self, row: &[u8], width: usize, x: usize) -> Option<u8> {
        match self {
            Self::Default => None,
            Self::SourcePixelByte {
                source_bytes_per_pixel,
                offset,
            } => row
                .get(x.checked_mul(source_bytes_per_pixel)?.checked_add(offset)?)
                .copied(),
            Self::SourcePixelWordByte {
                source_bytes_per_pixel,
                component,
                high_byte_offset,
            } => row
                .get(
                    x.checked_mul(source_bytes_per_pixel)?
                        .checked_add(component.checked_mul(2)?)?
                        .checked_add(high_byte_offset)?,
                )
                .copied(),
            Self::PackedAlphaBit15 { inverted } => {
                let start = x.checked_mul(2)?;
                let pixel = u16::from_le_bytes([*row.get(start)?, *row.get(start + 1)?]);
                let opaque = pixel & 0x8000 != 0;
                Some(if opaque ^ inverted { u8::MAX } else { 0 })
            }
            Self::SourcePlaneByte { plane } => {
                row.get(plane.checked_mul(width)?.checked_add(x)?).copied()
            }
        }
    }
}

struct PreparedRawData<'a> {
    data: Cow<'a, [u8]>,
    hidden_lanes: Option<HiddenPixelLanes>,
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn native_input_bits(mode: Mode) -> u8 {
    match mode {
        Mode::One => 1,
        Mode::ImageLuma8 | Mode::ImagePalette8 => 8,
        Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8 | Mode::ImagePaletteAlpha8 => 16,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => 16,
        Mode::ImageRgb8 | Mode::ImageLab8 | Mode::ImageHsv8 | Mode::ImageYCbCr8 => 24,
        Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageI32
        | Mode::ImageF32 => 32,
        Mode::ImageLumaA16 => 32,
        Mode::ImageRgb16 => 48,
        Mode::ImageRgba16 => 64,
        Mode::ImageRgb32F => 96,
        Mode::ImageRgba32F => 128,
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn validate_mode(mode: Mode) -> Result<(), PilError> {
    if mode.pillow_name().is_some() {
        FromBytesMode::from_mode(mode).map(|_| ())
    } else if matches!(
        mode,
        Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F
    ) {
        Ok(())
    } else {
        Err(PilError::ValueError("unrecognized image mode".into()))
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn raw_row_bytes(mode: Mode, width: u32) -> Result<usize, PilError> {
    let width = width as usize;
    if mode == Mode::One {
        return Ok(width.div_ceil(8));
    }
    width
        .checked_mul(usize::from(raw_bytes_per_pixel(mode)))
        .ok_or_else(|| PilError::DimensionError("image buffer size overflow".into()))
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn raw_bytes_per_pixel(mode: Mode) -> u8 {
    match mode {
        Mode::ImageLuma8 | Mode::ImagePalette8 => 1,
        Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8 | Mode::ImagePaletteAlpha8 => 2,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => 2,
        Mode::ImageRgb8 | Mode::ImageLab8 | Mode::ImageHsv8 | Mode::ImageYCbCr8 => 3,
        Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageI32
        | Mode::ImageF32 => 4,
        Mode::ImageLumaA16 => 4,
        Mode::ImageRgb16 => 6,
        Mode::ImageRgba16 => 8,
        Mode::ImageRgb32F => 12,
        Mode::ImageRgba32F => 16,
        Mode::One => 1,
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn decoder_input_row_bytes(width: u32, input_bits: u8, bit_planes: u8) -> Result<usize, PilError> {
    let width = width as usize;
    let row_bytes = if bit_planes > 1 {
        width.div_ceil(8).checked_mul(usize::from(bit_planes))
    } else {
        width
            .checked_mul(usize::from(input_bits))
            .map(|bits| bits.div_ceil(8))
    };
    row_bytes.ok_or_else(|| PilError::DimensionError("image buffer size overflow".into()))
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn effective_stride(stride: i32, row_bytes: usize) -> Result<usize, PilError> {
    if stride == 0 {
        return Ok(row_bytes);
    }
    let stride = usize::try_from(stride)
        .map_err(|_| PilError::ValueError("cannot decode image data".into()))?;
    if stride < row_bytes {
        return Err(PilError::ValueError("cannot decode image data".into()));
    }
    Ok(stride)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn complete_input_rows(data_len: usize, row_bytes: usize, stride: usize, height: u32) -> u32 {
    if row_bytes == 0 || data_len < row_bytes {
        return 0;
    }
    let available = 1usize.saturating_add((data_len - row_bytes) / stride);
    u32::try_from(available.min(height as usize)).unwrap_or(height)
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn packed_image_bytes(row_bytes: usize, height: u32) -> Result<usize, PilError> {
    row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| PilError::DimensionError("image buffer size overflow".into()))
}

// VERIFY: source=reviewed@2026-12-07; allocation=pending; parity=pending; benchmark=pending
fn attach_raw_hidden_lanes(image: &mut Image, lanes: HiddenPixelLanes) -> Result<(), PilError> {
    let Image::Loaded(data) = image else {
        return Err(PilError::InternalError(
            "raw hidden lanes require a loaded image".into(),
        ));
    };
    if !crate::image::try_make_dynamic_image_mut(&mut data.image)?
        .replace_hidden_pixel_lanes(Some(lanes))
    {
        return Err(PilError::InternalError(
            "raw decoder mode did not match its hidden pixel lanes".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn trim_data<'a>(data: Cow<'a, [u8]>, expected: usize) -> Cow<'a, [u8]> {
    match data {
        Cow::Borrowed(data) => Cow::Borrowed(&data[..expected]),
        Cow::Owned(mut data) => {
            data.truncate(expected);
            Cow::Owned(data)
        }
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn pack_rows(
    data: &[u8],
    input_row_bytes: usize,
    output_row_bytes: usize,
    stride: usize,
    dimensions: CheckedDims,
    orientation: i32,
    packed_bytes: usize,
    transform: RawDecoderTransform,
) -> Result<Vec<u8>, PilError> {
    let width = dimensions.width as usize;
    let rows = dimensions.height as usize;
    let mut packed = Vec::new();
    packed
        .try_reserve_exact(packed_bytes)
        .map_err(|_| PilError::MemoryError("unable to allocate raw image data".into()))?;
    packed.resize(packed_bytes, 0);
    for output_row in 0..rows {
        let input_row = if orientation < 0 {
            rows - 1 - output_row
        } else {
            output_row
        };
        let input_start = input_row * stride;
        let output_start = output_row * output_row_bytes;
        let input = &data[input_start..input_start + input_row_bytes];
        let output = &mut packed[output_start..output_start + output_row_bytes];
        transform_row(transform, width, input, output);
    }
    Ok(packed)
}
