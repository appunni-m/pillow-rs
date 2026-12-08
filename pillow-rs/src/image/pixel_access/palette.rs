//! Palette-indexed pixel color allocation and access.

use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::error::PilError;
use crate::image::{PaletteData, PaletteModel};

use super::super::Image;
use super::palette_components::{
    expand_palette_metadata, palette_component_matches_byte, palette_component_to_byte,
    palette_components_equal, try_clone_palette_components,
};
use super::{PaletteColorComponent, PutPixelValue};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(super) fn write_palette_entry(
    palette: &mut Vec<u8>,
    channels: usize,
    index: usize,
    color: &[u8],
) -> Result<(), PilError> {
    // Pillow 13.0 ImagePalette._new_color_index fills reserved slots with
    // zero-valued native entries before writing the selected color.
    let start = index
        .checked_mul(channels)
        .ok_or_else(|| PilError::MemoryError("palette index overflows".into()))?;
    let current_len = palette.len();
    let end = if start > current_len {
        start
    } else {
        start
            .checked_add(channels)
            .ok_or_else(|| PilError::MemoryError("palette entry size overflows".into()))?
            .min(current_len)
    };
    let new_len = current_len
        .max(start)
        .checked_sub(end - start)
        .and_then(|length| length.checked_add(color.len()))
        .ok_or_else(|| PilError::MemoryError("palette size overflows".into()))?;
    palette
        .try_reserve_exact(new_len.saturating_sub(current_len))
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    if start > current_len {
        palette.resize(start, 0);
    }
    palette.splice(start..end, color.iter().copied());
    Ok(())
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn palette_alpha_components(index: i64, alpha: i64) -> Result<PutPixelValue, PilError> {
    let mut components = try_vec_with_capacity(2)?;
    components.extend_from_slice(&[index, alpha]);
    Ok(PutPixelValue::Components(components))
}

impl Image {
    /// Adds a native four-channel color to a CMYK palette and returns its index.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(super) fn resolve_cmyk_palette_color(
        &mut self,
        values: &[i64],
        reserved: &[u32],
    ) -> Result<u8, PilError> {
        if values.len() != 4 {
            return Err(PilError::ValueError(
                "CMYK palette colors require four components".into(),
            ));
        }
        let Some(palette) = self.palette_data().and_then(PaletteData::cmyk_entries) else {
            return Err(PilError::InternalError(
                "CMYK palette mode has no native CMYK entries".into(),
            ));
        };
        if let Some(index) = palette.chunks_exact(4).position(|entry| {
            entry
                .iter()
                .zip(values)
                .all(|(&byte, &value)| i64::from(byte) == value)
        }) {
            return Ok(index as u8);
        }

        let entries = palette.len() / 4;
        let index = self.palette_allocation_index(entries, reserved, true)?;
        let mut palette = try_copy_slice(palette)?;
        let mut color = [0; 4];
        for (byte, &value) in color.iter_mut().zip(values) {
            *byte = u8::try_from(value)
                .map_err(|_| PilError::ValueError("bytes must be in range(0, 256)".into()))?;
        }
        write_palette_entry(&mut palette, 4, index, &color)?;
        self.replace_indexed_palette(&palette, "CMYK")?;
        Ok(index as u8)
    }

    /// Finds a CMYK palette color using Python's numeric tuple equality rules.
    // VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    pub(super) fn palette_float_match_cmyk_index(&self, color: &[f64]) -> Option<usize> {
        let PaletteData::Cmyk(palette) = self.palette_data()? else {
            return None;
        };
        palette.chunks_exact(4).position(|entry| {
            entry.len() == color.len()
                && entry
                    .iter()
                    .zip(color)
                    .all(|(&byte, &value)| f64::from(byte) == value)
        })
    }

    // VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    pub(super) fn palette_allocation_index(
        &self,
        entries: usize,
        reserved: &[u32],
        reuse_unused: bool,
    ) -> Result<usize, PilError> {
        // TODO(pillow-rs#3ptb): freeze P/PA parity for reserved metadata
        // indices in short palettes and full-palette reuse, including when
        // public Python `Image.info` overrides a retained palette-alpha marker.
        // Pillow skips `background`/`transparency`; `write_palette_entry`
        // zero-fills any skipped entries before writing at the selected slot.
        if let Some(index) = Self::next_palette_index(entries, reserved) {
            return Ok(index);
        }
        if !reuse_unused {
            return Err(PilError::ValueError(
                "cannot allocate more than 256 colors".into(),
            ));
        }
        let mut used = [false; 256];
        for index in self.tobytes()? {
            used[usize::from(index)] = true;
        }
        Self::highest_unused_palette_index(reserved, used.len(), |index| used[index])
            .ok_or_else(|| PilError::ValueError("cannot allocate more than 256 colors".into()))
    }

    /// Selects an ImagePalette allocation slot from its entry count and image
    /// histogram. Python keeps palette mutation and the public error cause;
    /// this method owns the slot-selection algorithm for the base Image path.
    #[doc(hidden)]
    #[must_use]
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    pub fn palette_allocation_index_from_histogram(
        entries: usize,
        reserved: &[u32],
        histogram: &[u64],
    ) -> Option<usize> {
        if let Some(index) = Self::next_palette_index(entries, reserved) {
            return Some(index);
        }
        Self::highest_unused_palette_index(reserved, histogram.len(), |index| histogram[index] != 0)
    }

    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    fn next_palette_index(entries: usize, reserved: &[u32]) -> Option<usize> {
        let mut next = entries;
        while next < 256 && Self::palette_index_is_reserved(next, reserved) {
            next += 1;
        }
        (next < 256).then_some(next)
    }

    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    fn highest_unused_palette_index(
        reserved: &[u32],
        histogram_len: usize,
        mut is_used: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        (0..histogram_len)
            .rev()
            .find(|&index| !is_used(index) && !Self::palette_index_is_reserved(index, reserved))
    }

    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    fn palette_index_is_reserved(index: usize, reserved: &[u32]) -> bool {
        u32::try_from(index).is_ok_and(|index| reserved.contains(&index))
    }

    /// Resolves an RGB(A) palette color before coordinate validation.
    ///
    /// Pillow allocates the palette entry even when the subsequent pixel
    /// coordinate fails. P returns its index; PA retains the separate alpha.
    /// Other values pass through unchanged.
    ///
    /// # Errors
    ///
    /// Returns a palette allocation or component-range error.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub fn prepare_putpixel_palette(
        &mut self,
        value: PutPixelValue,
        reserved: &[u32],
    ) -> Result<PutPixelValue, PilError> {
        if !self.has_palette_samples() {
            return Ok(value);
        }
        match value {
            PutPixelValue::FloatComponents(values) => {
                self.prepare_palette_float_components(&values, reserved)
            }
            PutPixelValue::Components(values) if matches!(values.len(), 3 | 4) => {
                self.prepare_palette_integer_components(&values, reserved)
            }
            value => Ok(value),
        }
    }

    /// Resolves a P-mode ImageOps color through its cloned palette.
    ///
    /// This reproduces ImagePalette.getcolor's append-only slot selection:
    /// existing entries retain their first index, while new entries append at
    /// the current end and fail once the palette already has 256 entries.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn resolve_palette_fill_color(
        &self,
        components: &[PaletteColorComponent],
    ) -> Result<(u8, Vec<u8>, Option<Vec<u8>>), PilError> {
        let rgba = self.palette_model() == Some(PaletteModel::Rgba);
        let mut color = try_clone_palette_components(components)?;
        if !rgba && color.len() == 4 {
            if !palette_component_matches_byte(&color[3], u8::MAX) {
                return Err(PilError::ValueError(
                    "cannot add non-opaque RGBA color to RGB palette".into(),
                ));
            }
            color.truncate(3);
        } else if rgba && color.len() == 3 {
            color
                .try_reserve_exact(1)
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            color.push(PaletteColorComponent::Integer(i64::from(u8::MAX)));
        }

        let channels = if rgba { 4 } else { 3 };
        if color.len() != channels {
            return Err(PilError::TypeError("unknown color specifier".into()));
        }
        let palette = if rgba {
            self.getpalette_rgba()?
        } else {
            self.try_palette()?
        }
        .unwrap_or_default();
        if let Some(index) = palette.chunks_exact(channels).position(|entry| {
            entry
                .iter()
                .zip(&color)
                .all(|(&byte, component)| palette_component_matches_byte(component, byte))
        }) {
            let (rgb, alpha) = expand_palette_metadata(palette, rgba)?;
            return Ok((index as u8, rgb, alpha));
        }

        let index = palette.len() / channels;
        if index >= 256 {
            return Err(PilError::ValueError(
                "cannot allocate more than 256 colors".into(),
            ));
        }
        let mut byte_color = try_vec_with_capacity(color.len())?;
        for component in &color {
            byte_color.push(palette_component_to_byte(component)?);
        }
        let start = index * channels;
        let end = (start + channels).min(palette.len());
        let capacity = palette
            .len()
            .checked_add(channels)
            .ok_or_else(|| PilError::MemoryError("palette size overflows".into()))?;
        let mut updated = try_vec_with_capacity(capacity)?;
        updated.extend_from_slice(&palette[..start]);
        updated.extend_from_slice(&byte_color);
        updated.extend_from_slice(&palette[end..]);
        let (rgb, alpha) = expand_palette_metadata(updated, rgba)?;
        Ok((index as u8, rgb, alpha))
    }

    /// Resolves numeric Draw tuple components through Pillow's P palette.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn prepare_draw_palette_tuple_components(
        &mut self,
        components: &[PaletteColorComponent],
        reserved: &[u32],
        color_cache: &mut Vec<(Vec<PaletteColorComponent>, u8)>,
    ) -> Result<PutPixelValue, PilError> {
        let palette_model = self.palette_model().unwrap_or(PaletteModel::Rgb);
        let cmyk_palette = palette_model == PaletteModel::Cmyk;
        let rgba_palette = palette_model == PaletteModel::Rgba;
        let color = Self::normalize_draw_palette_color(components, rgba_palette, cmyk_palette)?;

        if let Some((_, index)) = color_cache
            .iter()
            .find(|(cached, _)| palette_components_equal(cached, &color))
        {
            return Ok(PutPixelValue::Integer(i64::from(*index)));
        }

        let mut lookup_color = try_vec_with_capacity(color.len())?;
        for component in &color {
            lookup_color.push(match component {
                PaletteColorComponent::Integer(value) => *value as f64,
                PaletteColorComponent::WideInteger { .. } => f64::NAN,
                PaletteColorComponent::Float(value) => *value,
            });
        }
        let matching_index = if cmyk_palette {
            self.palette_float_match_cmyk_index(&lookup_color)
        } else {
            self.palette_float_match_index(&lookup_color, rgba_palette)
        };
        if let Some(index) = matching_index {
            color_cache
                .try_reserve(1)
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            color_cache.push((color, index as u8));
            return Ok(PutPixelValue::Integer(index as i64));
        }

        let index = self.draw_palette_allocation_index(reserved)?;
        // Pillow inserts the ImagePalette.colors key after choosing a slot but
        // before `bytes(color)` validates component types and ranges. Retain
        // that mutation even when the conversion below returns an error.
        let cached_color = try_clone_palette_components(&color)?;
        color_cache
            .try_reserve(1)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        color_cache.push((cached_color, index as u8));

        let mut integer_color = try_vec_with_capacity(color.len())?;
        for component in &color {
            match component {
                PaletteColorComponent::Integer(value) if (0..=255).contains(value) => {
                    integer_color.push(*value);
                }
                PaletteColorComponent::Integer(_) | PaletteColorComponent::WideInteger { .. } => {
                    return Err(PilError::ValueError(
                        "bytes must be in range(0, 256)".into(),
                    ));
                }
                PaletteColorComponent::Float(_) => {
                    return Err(PilError::TypeError(
                        "'float' object cannot be interpreted as an integer".into(),
                    ));
                }
            }
        }

        let channels = if rgba_palette || cmyk_palette { 4 } else { 3 };
        if integer_color.len() == channels {
            return self.prepare_palette_integer_components(&integer_color, reserved);
        }

        if integer_color.is_empty() {
            return Ok(PutPixelValue::Integer(index as i64));
        }

        self.store_draw_palette_color(index, channels, &integer_color, palette_model)?;
        Ok(PutPixelValue::Integer(index as i64))
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn normalize_draw_palette_color(
        components: &[PaletteColorComponent],
        rgba_palette: bool,
        cmyk_palette: bool,
    ) -> Result<Vec<PaletteColorComponent>, PilError> {
        let mut color = try_clone_palette_components(components)?;
        if rgba_palette && color.len() == 3 {
            color
                .try_reserve_exact(1)
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            color.push(PaletteColorComponent::Integer(255));
        } else if !rgba_palette && !cmyk_palette && color.len() == 4 {
            let opaque = match &color[3] {
                PaletteColorComponent::Integer(value) => *value == 255,
                PaletteColorComponent::Float(value) => *value == 255.0,
                PaletteColorComponent::WideInteger { .. } => false,
            };
            if !opaque {
                return Err(PilError::ValueError(
                    "cannot add non-opaque RGBA color to RGB palette".into(),
                ));
            }
            color.truncate(3);
        }
        // Pillow's ImagePalette.getcolor normalizes only RGB and RGBA tuples.
        // CMYK uses four bytes to choose a slot but writes bytes(color) as
        // supplied, including non-four-item tuples that alter the raw buffer.
        Ok(color)
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn store_draw_palette_color(
        &mut self,
        index: usize,
        channels: usize,
        color: &[i64],
        palette_model: PaletteModel,
    ) -> Result<(), PilError> {
        let cmyk_palette = palette_model == PaletteModel::Cmyk;
        let rgba_palette = palette_model == PaletteModel::Rgba;
        let mut palette = if cmyk_palette {
            self.palette_data()
                .and_then(PaletteData::cmyk_entries)
                .map(try_copy_slice)
                .transpose()?
        } else if rgba_palette {
            self.getpalette_rgba()?
        } else {
            self.try_palette()?
        }
        .unwrap_or_default();
        let start = index * channels;
        if start < palette.len() {
            let end = (start + channels).min(palette.len());
            if color.len() > end - start {
                palette
                    .try_reserve_exact(color.len() - (end - start))
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
            }
            palette.splice(start..end, color.iter().map(|&value| value as u8));
        } else {
            palette
                .try_reserve_exact(color.len())
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            palette.extend(color.iter().map(|&value| value as u8));
        }
        // Pillow's public Python ImagePalette retains arbitrary trailing bytes
        // in its own buffer. This core path installs only complete palette
        // entries used by indexed pixels; the wrapper keeps its buffer intact.
        self.replace_indexed_palette_from_draw(&palette, palette_model.pillow_name())
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=none; parity=pending; benchmark=pending
    pub(super) fn draw_palette_allocation_index(
        &self,
        reserved: &[u32],
    ) -> Result<usize, PilError> {
        let palette_model = self.palette_model().unwrap_or(PaletteModel::Rgb);
        let cmyk_palette = palette_model == PaletteModel::Cmyk;
        let entries = if cmyk_palette {
            self.palette_data()
                .and_then(PaletteData::cmyk_entries)
                .map(|palette| palette.len() / 4)
        } else {
            self.palette_rgb_bytes().map(|palette| palette.len() / 3)
        };
        let entries = entries.unwrap_or_default();
        self.palette_allocation_index(entries, reserved, true)
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=none; parity=pending; benchmark=pending
    fn palette_float_match_index(&self, color: &[f64], rgba_palette: bool) -> Option<usize> {
        if rgba_palette {
            if color.len() != 4 {
                return None;
            }
            let palette = self.palette_rgb_bytes()?;
            let alpha = if self.pending_palette_transparency().is_none() {
                self.palette_alpha_bytes().unwrap_or_default()
            } else {
                &[]
            };
            palette
                .chunks_exact(3)
                .enumerate()
                .position(|(index, entry)| {
                    entry
                        .iter()
                        .zip(&color[..3])
                        .all(|(&byte, &value)| f64::from(byte) == value)
                        && f64::from(alpha.get(index).copied().unwrap_or(255)) == color[3]
                })
        } else {
            if color.len() != 3 {
                return None;
            }
            self.palette_rgb_bytes()?.chunks_exact(3).position(|entry| {
                entry
                    .iter()
                    .zip(color)
                    .all(|(&byte, &value)| f64::from(byte) == value)
            })
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn normalize_palette_float_color(&self, values: &[f64]) -> Result<(Vec<f64>, bool), PilError> {
        let rgba_palette = self.palette_model() == Some(PaletteModel::Rgba);
        let mut color = try_copy_slice(values)?;
        if rgba_palette && color.len() == 3 {
            color
                .try_reserve_exact(1)
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            color.push(255.0);
        } else if !rgba_palette && color.len() == 4 {
            if color[3] != 255.0 {
                return Err(PilError::ValueError(
                    "cannot add non-opaque RGBA color to RGB palette".into(),
                ));
            }
            color.truncate(3);
        }
        Ok((color, rgba_palette))
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn prepare_palette_float_components(
        &self,
        values: &[f64],
        reserved: &[u32],
    ) -> Result<PutPixelValue, PilError> {
        // NO_PILLOW_SUPPORT: this typed Rust input path cannot mutate the
        // Python ImagePalette.colors cache. Public Python list/tuple writes
        // resolve through ImagePalette.getcolor before reaching this helper.
        // TODO(pillow-rs#3ptb): verify the public wrapper's cache side effects
        // for float colors and noncanonical tuple arities in frozen parity.
        let pa = self.known_mode_identity() == Some(crate::raster::Mode::ImagePaletteAlpha8);
        let cmyk_palette = !pa && self.palette_model() == Some(PaletteModel::Cmyk);
        let (color, rgba) = if cmyk_palette {
            (try_copy_slice(values)?, false)
        } else {
            self.normalize_palette_float_color(values)?
        };
        let matching_index = if cmyk_palette {
            self.palette_float_match_cmyk_index(&color)
        } else {
            self.palette_float_match_index(&color, rgba)
        };
        if let Some(index) = matching_index {
            return Ok(if pa {
                let mut components = try_vec_with_capacity(2)?;
                components.extend_from_slice(&[index as i64, 255]);
                PutPixelValue::Components(components)
            } else {
                PutPixelValue::Integer(index as i64)
            });
        }
        if pa {
            let entries = self
                .palette_rgb_bytes()
                .map(|palette| palette.len() / 3)
                .unwrap_or_default();
            self.palette_allocation_index(entries, reserved, false)?;
        } else {
            self.ensure_draw_palette_entry_available(reserved)?;
        }
        Err(PilError::TypeError(
            "'float' object cannot be interpreted as an integer".into(),
        ))
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn prepare_palette_integer_components(
        &mut self,
        values: &[i64],
        reserved: &[u32],
    ) -> Result<PutPixelValue, PilError> {
        let pa = self.known_mode_identity() == Some(crate::raster::Mode::ImagePaletteAlpha8);
        if !pa && self.palette_model() == Some(PaletteModel::Cmyk) {
            // This typed core route handles one native four-byte CMYK color.
            // The Python Image wrapper resolves public three/four-item tuples
            // through ImagePalette.getcolor before calling ImagingCore.
            let index = self.resolve_cmyk_palette_color(values, reserved)?;
            return Ok(PutPixelValue::Integer(i64::from(index)));
        }
        let alpha = values.get(3).copied().unwrap_or(255);
        let rgba_palette = self.palette_model() == Some(PaletteModel::Rgba);
        if !pa && !rgba_palette && alpha != 255 {
            return Err(PilError::ValueError(
                "cannot add non-opaque RGBA color to RGB palette".into(),
            ));
        }
        if pa {
            let entries = self
                .palette_rgb_bytes()
                .map(|palette| palette.len() / 3)
                .unwrap_or_default();
            if entries >= 256 {
                // Allocation precedes bytes(color). A full PA palette cannot
                // allocate through Pillow's histogram path, even if a later
                // component conversion would fail for another reason.
                let color = [values[0] as f64, values[1] as f64, values[2] as f64, 255.0];
                let color = &color[..if rgba_palette { 4 } else { 3 }];
                if let Some(index) = self.palette_float_match_index(color, rgba_palette) {
                    return palette_alpha_components(index as i64, alpha);
                }
                return Err(PilError::ValueError(
                    "cannot allocate more than 256 colors".into(),
                ));
            }
        }
        if !pa
            && (values[..3].iter().any(|&value| !(0..=255).contains(&value))
                || (rgba_palette
                    && values
                        .get(3)
                        .is_some_and(|&value| !(0..=255).contains(&value))))
        {
            // Pillow selects an available palette index before `bytes(color)`
            // validates component ranges. If the palette cannot allocate,
            // that failure takes precedence over the byte-range error.
            self.ensure_draw_palette_entry_available(reserved)?;
        }
        let mut color = [0u8; 3];
        for (byte, &value) in color.iter_mut().zip(&values[..3]) {
            *byte = u8::try_from(value)
                .map_err(|_| PilError::ValueError("bytes must be in range(0, 256)".into()))?;
        }
        let index = if rgba_palette {
            let palette_alpha = if pa {
                255
            } else {
                u8::try_from(alpha)
                    .map_err(|_| PilError::ValueError("bytes must be in range(0, 256)".into()))?
            };
            self.resolve_rgba_palette_color(
                [color[0], color[1], color[2], palette_alpha],
                pa,
                reserved,
            )?
        } else {
            let (index, palette) = self.resolve_palette_color_with_reserved(color, reserved)?;
            if let Some(palette) = palette {
                self.replace_indexed_palette(&palette, "RGB")?;
            }
            index
        };
        if pa {
            palette_alpha_components(i64::from(index), alpha)
        } else {
            Ok(PutPixelValue::Integer(i64::from(index)))
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn resolve_rgba_palette_color(
        &mut self,
        color: [u8; 4],
        pa: bool,
        reserved: &[u32],
    ) -> Result<u8, PilError> {
        let lookup = color.map(f64::from);
        if let Some(index) = self.palette_float_match_index(&lookup, true) {
            return Ok(index as u8);
        }
        let mut palette = self.getpalette_rgba()?.unwrap_or_default();
        let entries = palette.len() / 4;
        let index = self.palette_allocation_index(entries, reserved, !pa)?;
        if index >= entries {
            // Match ImagePalette's direct append even when the returned index
            // was advanced past reserved background/transparency slots.
            palette
                .try_reserve_exact(color.len())
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            palette.extend_from_slice(&color);
        } else {
            palette[index * 4..index * 4 + 4].copy_from_slice(&color);
        }
        self.replace_indexed_palette(&palette, "RGBA")?;
        Ok(index as u8)
    }
}
