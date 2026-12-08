//! Indexed color table access and mutation methods for [`Image`].

use image_slash_star::ImageInfo;

use crate::error::PilError;
use crate::raster::DynamicImage;
use crate::raster::Mode;

use super::PalettedData;

/// Palette color model; independent of the indexed raster's [`Mode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteModel {
    /// Three channels per palette entry.
    Rgb,
    /// RGB plus alpha per palette entry.
    Rgba,
    /// Cyan, magenta, yellow, and black per palette entry.
    Cmyk,
}

impl PaletteModel {
    /// Parses one of Pillow's palette model names at a host boundary.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub fn from_pillow_name(name: &str) -> Option<Self> {
        match name {
            "RGB" => Some(Self::Rgb),
            "RGBA" => Some(Self::Rgba),
            "CMYK" => Some(Self::Cmyk),
            _ => None,
        }
    }

    /// Applies Pillow's high-level rawmode-to-palette-model rule.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub(crate) fn inferred_from_rawmode(rawmode: &str) -> Self {
        if rawmode.starts_with("CMYK") {
            Self::Cmyk
        } else if rawmode.contains('A') {
            Self::Rgba
        } else {
            Self::Rgb
        }
    }

    /// Returns Pillow's public palette model spelling.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub const fn pillow_name(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::Rgba => "RGBA",
            Self::Cmyk => "CMYK",
        }
    }

    /// Returns the entry slice width used by Pillow-compatible palette remap.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub const fn remap_palette_bands(self) -> usize {
        match self {
            Self::Rgba => 4,
            // Pillow selects three source bytes per CMYK map entry before
            // installing those selected bytes as a CMYK palette.
            Self::Rgb | Self::Cmyk => 3,
        }
    }

    /// Returns the raw layout Pillow uses when installing a remap index table.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub const fn remap_mapping_rawmode(self) -> &'static str {
        match self {
            Self::Rgb => "RGB;L",
            Self::Rgba => "RGBA;L",
            Self::Cmyk => "CMYK;L",
        }
    }

    /// Builds a typed color table whose luma value is each remapped index.
    ///
    /// RemapPalette installs this intermediate table before converting the
    /// copied indexed image to L. CMYK uses zero C/M/Y and inverse K so its
    /// RGB projection is the same grayscale value as the mapping index.
    // TODO(pillow-rs#3ptb): compare CMYK outputs with Pillow's three-byte map
    // stride and four-plane CMYK;L install before deciding output policy.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn remap_mapping_palette(self, mapping: &[u8]) -> Result<Vec<u8>, PilError> {
        let bands = match self {
            Self::Rgb => 3,
            Self::Rgba | Self::Cmyk => 4,
        };
        let palette_length = mapping
            .len()
            .checked_mul(bands)
            .ok_or_else(|| PilError::MemoryError("palette size overflowed".into()))?;
        let mut palette = try_palette_buffer(palette_length)?;
        match self {
            Self::Rgb | Self::Rgba => {
                for _ in 0..bands {
                    palette.extend_from_slice(mapping);
                }
            }
            Self::Cmyk => {
                palette.resize(mapping.len() * 3, 0);
                palette.extend(mapping.iter().map(|&index| u8::MAX - index));
            }
        }
        Ok(palette)
    }

    /// Returns the Pillow raster identity used to decode this palette model.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub(crate) const fn raster_mode(self) -> Mode {
        match self {
            Self::Rgb => Mode::ImageRgb8,
            Self::Rgba => Mode::ImageRgba8,
            Self::Cmyk => Mode::ImageCmyk8,
        }
    }
}

/// Pillow-owned palette color model, independent of the indexed raster mode.
///
/// RGB and RGBA bytes remain in the existing RGB/alpha fields. CMYK retains
/// its complete native entries here, while `PalettedData::palette` holds the
/// corresponding RGB projection for operations whose output requires RGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteData {
    /// Three byte color entries.
    Rgb,
    /// RGB color entries with a separate per-entry alpha table.
    Rgba,
    /// Complete native CMYK palette entries, retained alongside the RGB
    /// projection. Pillow's palette entry count ignores a partial input tail.
    Cmyk(Vec<u8>),
}

impl PaletteData {
    /// Returns the typed color model retained by this palette.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub(crate) const fn model(&self) -> PaletteModel {
        match self {
            Self::Rgb => PaletteModel::Rgb,
            Self::Rgba => PaletteModel::Rgba,
            Self::Cmyk(_) => PaletteModel::Cmyk,
        }
    }

    /// Infers the attached RGB palette model from its separate alpha table.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub(crate) fn from_alpha(alpha: &[u8]) -> Self {
        if alpha.is_empty() {
            Self::Rgb
        } else {
            Self::Rgba
        }
    }

    /// Returns Pillow's public palette model name.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub const fn mode_name(&self) -> &'static str {
        self.model().pillow_name()
    }

    /// Returns the native CMYK palette byte buffer when this palette uses it.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[must_use]
    pub fn cmyk_entries(&self) -> Option<&[u8]> {
        match self {
            Self::Cmyk(entries) => Some(entries),
            Self::Rgb | Self::Rgba => None,
        }
    }

    /// Applies Pillow's four-byte palette alpha transition.
    ///
    /// Pillow relabels the native four-byte entries as RGBA. For CMYK this
    /// means C, M, Y become RGB and K becomes alpha; incomplete trailing input
    /// bytes are outside the native palette entry count and are discarded.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn transition_to_rgba(
        &mut self,
        rgb: &mut Vec<u8>,
        alpha: &mut Vec<u8>,
    ) -> Result<(), PilError> {
        if let Self::Cmyk(entries) = self {
            let entry_count = entries.len() / 4;
            let rgb_length = entry_count
                .checked_mul(3)
                .ok_or_else(|| PilError::MemoryError("palette size overflowed".into()))?;
            let mut channels = try_palette_buffer(rgb_length)?;
            let mut palette_alpha = try_palette_buffer(entry_count)?;
            for entry in entries.chunks_exact(4) {
                channels.extend_from_slice(&entry[..3]);
                palette_alpha.push(entry[3]);
            }
            *rgb = channels;
            *alpha = palette_alpha;
        }
        *self = Self::Rgba;
        Ok(())
    }
}

/// Clones owned palette metadata while reporting allocation failures.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn try_clone_palette_data(data: &PaletteData) -> Result<PaletteData, PilError> {
    match data {
        PaletteData::Rgb => Ok(PaletteData::Rgb),
        PaletteData::Rgba => Ok(PaletteData::Rgba),
        PaletteData::Cmyk(entries) => Ok(PaletteData::Cmyk(try_copy_palette_slice(entries)?)),
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(super) fn padded_palette(rgb: &[u8]) -> Result<Vec<u8>, PilError> {
    const PALETTE_BYTES: usize = 768;
    let mut palette = try_palette_buffer(PALETTE_BYTES)?;
    palette.extend_from_slice(&rgb[..rgb.len().min(PALETTE_BYTES)]);
    palette.resize(PALETTE_BYTES, 0);
    Ok(palette)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn try_palette_buffer<T>(capacity: usize) -> Result<Vec<T>, PilError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(capacity)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    Ok(buffer)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn try_copy_palette_slice<T: Copy>(values: &[T]) -> Result<Vec<T>, PilError> {
    let mut copy = try_palette_buffer(values.len())?;
    copy.extend_from_slice(values);
    Ok(copy)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn try_clone_palette_component(
    component: &crate::image::PaletteColorComponent,
) -> Result<crate::image::PaletteColorComponent, PilError> {
    use crate::image::PaletteColorComponent;

    match component {
        PaletteColorComponent::Integer(value) => Ok(PaletteColorComponent::Integer(*value)),
        PaletteColorComponent::Float(value) => Ok(PaletteColorComponent::Float(*value)),
        PaletteColorComponent::WideInteger {
            negative,
            magnitude,
        } => Ok(PaletteColorComponent::WideInteger {
            negative: *negative,
            magnitude: try_copy_palette_slice(magnitude)?,
        }),
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn split_palette_data(
    data: &[u8],
    model: PaletteModel,
    rawmode: &str,
) -> Result<(Vec<u8>, Vec<u8>, PaletteData), PilError> {
    // The raw decoder applies Pillow's complete-entry count, 256-entry limit,
    // and partial-tail handling for native and converted layouts alike.
    let normalized =
        crate::image::RawDecoderPlan::decode_palette_data(model.raster_mode(), rawmode, data)?;
    split_normalized_palette_data(normalized, model)
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn split_normalized_palette_data(
    normalized: Vec<u8>,
    model: PaletteModel,
) -> Result<(Vec<u8>, Vec<u8>, PaletteData), PilError> {
    match model {
        PaletteModel::Rgb => Ok((normalized, Vec::new(), PaletteData::Rgb)),
        PaletteModel::Rgba => {
            let entry_count = normalized.len() / 4;
            let rgb_length = entry_count
                .checked_mul(3)
                .ok_or_else(|| PilError::MemoryError("palette size overflowed".into()))?;
            let mut rgb = try_palette_buffer(rgb_length)?;
            let mut alpha = try_palette_buffer(entry_count)?;
            for color in normalized.chunks_exact(4) {
                rgb.extend_from_slice(&color[..3]);
                alpha.push(color[3]);
            }
            Ok((rgb, alpha, PaletteData::Rgba))
        }
        PaletteModel::Cmyk => {
            let entry_count = normalized.len() / 4;
            let rgb_length = entry_count
                .checked_mul(3)
                .ok_or_else(|| PilError::MemoryError("palette size overflowed".into()))?;
            let mut rgb = try_palette_buffer(rgb_length)?;
            for color in normalized.chunks_exact(4) {
                rgb.extend_from_slice(&crate::color::cmyk_pixel_to_rgb([
                    color[0], color[1], color[2], color[3],
                ]));
            }
            Ok((rgb, Vec::new(), PaletteData::Cmyk(normalized)))
        }
    }
}

/// Converts host-produced palette bytes into the core's RGB, alpha, and model
/// representation without losing native RGBA or CMYK entries.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn palette_entries_to_rgb(
    data: &[u8],
    model: PaletteModel,
) -> Result<(Vec<u8>, Vec<u8>, PaletteData), PilError> {
    let channels = match model {
        PaletteModel::Rgb => 3,
        PaletteModel::Rgba | PaletteModel::Cmyk => 4,
    };
    let complete_size = data.len() / channels * channels;
    let normalized = try_copy_palette_slice(&data[..complete_size])?;
    split_normalized_palette_data(normalized, model)
}

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn clear_pending_palette_alpha(info: &mut Option<ImageInfo>) {
    let Some(palette) = info.as_mut().and_then(|info| info.palette.as_mut()) else {
        return;
    };
    palette.alpha.clear();
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn expand_palette(
    indices: &crate::raster::GrayImage,
    palette: &[u8],
    palette_alpha: &[u8],
) -> Result<DynamicImage, PilError> {
    let width = indices.width();
    let height = indices.height();
    let channels = if palette_alpha.is_empty() { 3 } else { 4 };
    let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, channels)?;
    if indices.as_raw().len() != dimensions.total_pixels() {
        return Err(PilError::InternalError(
            "palette expansion source storage did not match its dimensions".into(),
        ));
    }
    let mut output = dimensions.try_alloc_buffer()?;
    for (pixel, &index) in indices.as_raw().iter().enumerate() {
        let palette_offset = usize::from(index) * 3;
        let output_offset = pixel * usize::from(channels);
        output[output_offset] = palette.get(palette_offset).copied().unwrap_or(0);
        output[output_offset + 1] = palette.get(palette_offset + 1).copied().unwrap_or(0);
        output[output_offset + 2] = palette.get(palette_offset + 2).copied().unwrap_or(0);
        if channels == 4 {
            output[output_offset + 3] = palette_alpha
                .get(usize::from(index))
                .copied()
                .unwrap_or(255);
        }
    }
    if channels == 3 {
        let image = crate::raster::RgbImage::from_raw(width, height, output).ok_or_else(|| {
            PilError::InternalError("RGB palette expansion shape mismatch".into())
        })?;
        Ok(DynamicImage::ImageRgb8(image))
    } else {
        let image = crate::raster::RgbaImage::from_raw(width, height, output).ok_or_else(|| {
            PilError::InternalError("RGBA palette expansion shape mismatch".into())
        })?;
        Ok(DynamicImage::ImageRgba8(image))
    }
}

/// Expands Pillow `PA` samples through their RGB palette.
///
/// Unlike `P`, `PA` owns alpha per pixel. Pillow therefore ignores any alpha
/// attached to the palette while converting `PA` to `RGBA`.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn expand_palette_alpha(
    indices_alpha: &crate::raster::GrayAlphaImage,
    palette: &[u8],
) -> Result<DynamicImage, PilError> {
    let mut rgb_by_index = [[0u8; 3]; 256];
    for (index, rgb) in rgb_by_index.iter_mut().enumerate() {
        let base = index * 3;
        *rgb = [
            palette.get(base).copied().unwrap_or(0),
            palette.get(base + 1).copied().unwrap_or(0),
            palette.get(base + 2).copied().unwrap_or(0),
        ];
    }

    let width = indices_alpha.width();
    let height = indices_alpha.height();
    let source_dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, 2)?;
    let samples = indices_alpha.as_raw();
    if samples.len() != source_dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "palette-alpha expansion source storage did not match its dimensions".into(),
        ));
    }
    let output_dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, 4)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    for (pixel, sample) in samples.chunks_exact(2).enumerate() {
        let rgb = rgb_by_index[usize::from(sample[0])];
        let output_offset = pixel * 4;
        output[output_offset..output_offset + 3].copy_from_slice(&rgb);
        output[output_offset + 3] = sample[1];
    }
    let image = crate::raster::RgbaImage::from_raw(width, height, output).ok_or_else(|| {
        PilError::InternalError("RGBA palette-alpha expansion shape mismatch".into())
    })?;
    Ok(DynamicImage::ImageRgba8(image))
}

/// Return mutable palette state without treating internal zero padding as
/// encoded palette entries.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(super) fn operational_palette_ref(data: &PalettedData) -> &[u8] {
    let Some(source_palette) = data
        .info
        .as_ref()
        .and_then(|info| info.palette.as_ref())
        .map(|palette| &palette.rgb)
    else {
        return &data.palette;
    };
    if data.palette.starts_with(source_palette)
        && data.palette[source_palette.len()..]
            .iter()
            .all(|&component| component == 0)
    {
        source_palette
    } else {
        &data.palette
    }
}

mod access;
mod mutation;
mod remap;
