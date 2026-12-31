//! Pillow-compatible byte export methods for [`Image`].

use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::error::PilError;
use crate::format::parse_format_str;

use std::sync::Arc;

use crate::raster::{DynamicImage, GenericImageView, Mode};

use super::Image;
use super::data_access::{is_l16_identity, l16_identity_uses_big_endian};

/// Host-neutral input for converting Pillow's scalar `ImagingCore` view to bytes.
#[derive(Debug, Clone)]
pub enum ImagingCoreBytesInput {
    /// A one-band sequence of integer samples.
    Scalars(Vec<i64>),
    /// A one-band sequence of floating-point samples.
    Floats(Vec<f64>),
    /// A multiband or otherwise non-scalar sequence.
    Multiband,
}

/// Converts scalar `ImagingCore` samples to bytes with Pillow's errors.
// VERIFY: source=reviewed@2026-12-10; allocation=fallible-propagated; parity=pending; benchmark=pending
pub fn imaging_core_to_bytes(input: ImagingCoreBytesInput) -> Result<Vec<u8>, PilError> {
    match input {
        ImagingCoreBytesInput::Scalars(values) => {
            let mut bytes = try_vec_with_capacity(values.len())?;
            for value in values {
                bytes.push(
                    u8::try_from(value).map_err(|_| {
                        PilError::ValueError("bytes must be in range(0, 256)".into())
                    })?,
                );
            }
            Ok(bytes)
        }
        // Pillow's bytes(list[float]) path reports the element type rather than
        // exposing the binding's internal sequence classification.
        ImagingCoreBytesInput::Floats(_) => Err(PilError::TypeError(
            "'float' object cannot be interpreted as an integer".into(),
        )),
        // ImagingCore returns tuples for multiband pixels, so Python's bytes()
        // reports the tuple element type exactly as Pillow does.
        ImagingCoreBytesInput::Multiband => Err(PilError::TypeError(
            "'tuple' object cannot be interpreted as an integer".into(),
        )),
    }
}

/// Owns either an immutable materialized image or bytes produced by a packer.
enum ImageByteExport {
    Shared(Arc<DynamicImage>),
    Packed(Vec<u8>),
}

impl AsRef<[u8]> for ImageByteExport {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Shared(image) => image.as_bytes(),
            Self::Packed(bytes) => bytes,
        }
    }
}

/// Pack validated luma rows using Pillow's nonzero-pixel rule and MSB order.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn pack_mode1_rows(pixels: &[u8], width: usize, height: usize) -> Result<Vec<u8>, PilError> {
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    debug_assert!(pixels.len() >= width * height);
    let row_bytes = width.div_ceil(8);
    let packed_len = row_bytes * height;
    let mut packed = try_vec_with_capacity(packed_len)?;
    packed.resize(packed_len, 0);
    for (source, destination) in pixels
        .chunks_exact(width)
        .zip(packed.chunks_exact_mut(row_bytes))
    {
        let (blocks, tail) = source.as_chunks::<8>();
        for (block, byte) in blocks.iter().zip(destination.iter_mut()) {
            let word = u64::from_le_bytes(*block);
            // Low-seven-bit sums cannot carry between bytes. Combining the
            // sum's high bit with the original high bit tests every byte for
            // nonzero, including values other than the usual 0/255 pair.
            let flags = (((word & 0x7f7f_7f7f_7f7f_7f7f) + 0x7f7f_7f7f_7f7f_7f7f) | word)
                & 0x8080_8080_8080_8080;
            // Gather byte flags into MSB-first pixel order. Discarding the
            // product's upper bits is intentional; input byte order is explicit.
            *byte = ((flags >> 7).wrapping_mul(0x8040_2010_0804_0201) >> 56) as u8;
        }
        if !tail.is_empty() {
            destination[blocks.len()] = tail.iter().enumerate().fold(0, |byte, (bit, &pixel)| {
                byte | (u8::from(pixel != 0) << (7 - bit))
            });
        }
    }
    Ok(packed)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn l16_bytes_in_mode_order(bytes: &[u8], mode_is_big_endian: bool) -> Result<Vec<u8>, PilError> {
    if cfg!(target_endian = "big") == mode_is_big_endian {
        return try_copy_slice(bytes);
    }
    let mut ordered = try_vec_with_capacity(bytes.len())?;
    for sample in bytes.chunks_exact(2) {
        ordered.extend_from_slice(&[sample[1], sample[0]]);
    }
    Ok(ordered)
}

/// Appends a decimal `u32` without creating a temporary string.
// VERIFY: source=reviewed@2026-12-10; allocation=caller-reserved; parity=pending; benchmark=pending
fn append_decimal_u32(output: &mut Vec<u8>, mut value: u32) {
    let mut digits = [0u8; 10];
    let mut first = digits.len();
    loop {
        first -= 1;
        digits[first] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    output.extend_from_slice(&digits[first..]);
}

impl Image {
    /// Resolves Pillow's explicit save format or a host-supplied path
    /// extension before encoding.
    ///
    /// Filesystem access and extension extraction remain in host bindings, but
    /// format validity and Pillow's public error categories are shared here.
    pub fn resolve_save_format(
        explicit: Option<&str>,
        extension: Option<&str>,
    ) -> Result<String, PilError> {
        if let Some(format) = explicit {
            parse_format_str(format)
                .map(|_| format.to_owned())
                .map_err(|_| PilError::KeyError(format.to_owned()))
        } else {
            let extension = extension.ok_or_else(|| {
                // Pillow's Image.save extension lookup reports an empty
                // suffix as a ValueError with this exact public message.
                PilError::ValueError("unknown file extension: ".into())
            })?;
            let extension = extension.strip_prefix('.').unwrap_or(extension);
            if extension.is_empty() {
                return Err(PilError::ValueError("unknown file extension: ".into()));
            }
            parse_format_str(extension)
                .map(|_| extension.to_owned())
                .map_err(|_| PilError::ValueError(format!("unknown file extension: .{extension}")))
        }
    }

    /// Returns raw image bytes in the image's current Pillow mode.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization or mode-specific byte packing
    /// fails.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub fn tobytes(&self) -> Result<Vec<u8>, PilError> {
        self.tobytes_mode(self.mode_identity()?)
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn tobytes_mode(&self, mode: Mode) -> Result<Vec<u8>, PilError> {
        let palette_bytes = match self {
            Image::Loaded(data) => data.palette.as_deref().map(<[u8]>::len),
            Image::Paletted(data) => Some(data.palette.len()),
            Image::Bytes { info, .. } => info
                .as_ref()
                .and_then(|info| info.palette.as_ref())
                .map(|palette| palette.rgb.len()),
            Image::Pipeline { palette, ops, .. } => {
                palette.as_deref().map(<[u8]>::len).or_else(|| {
                    ops.palette_output()
                        .and_then(|output| output.palette.as_ref().map(Vec::len))
                })
            }
        };
        if palette_bytes.is_some_and(|length| length > 768) {
            return Err(PilError::ValueError("invalid palette size".to_owned()));
        }
        if let Image::Paletted(data) = self {
            return try_copy_slice(data.indices.as_bytes());
        }
        let image = self.materialized_shared()?;
        if matches!(mode, Mode::ImageI32 | Mode::ImageF32) {
            return try_copy_slice(image.as_bytes());
        }
        if is_l16_identity(mode) {
            return l16_bytes_in_mode_order(image.as_bytes(), l16_identity_uses_big_endian(mode));
        }
        if mode == Mode::One {
            return pack_mode1_rows(
                image.as_bytes(),
                image.width() as usize,
                image.height() as usize,
            );
        }
        if mode == Mode::ImageLab8 {
            let mut output = try_copy_slice(image.as_bytes())?;
            super::lab_carrier::shift_packed_chroma(&mut output);
            return Ok(output);
        }
        try_copy_slice(image.as_bytes())
    }

    /// Returns one byte per logical image sample.
    ///
    /// Unlike [`Image::tobytes`], mode `"1"` is expanded to one `0` or `255`
    /// byte per pixel. This matches the sequence representation of Pillow's
    /// internal `ImagingCore`, which bitmap-font masks expose directly.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when the image cannot be materialized.
    pub fn tobytes_unpacked(&self) -> Result<Vec<u8>, PilError> {
        if self.mode_identity()? == crate::raster::Mode::One {
            return Ok(self.materialized_shared()?.to_luma8().into_raw());
        }
        self.tobytes()
    }

    /// Returns raw image bytes using an explicit mode override.
    ///
    /// This is the typed form of [`Image::tobytes`]. `ImageF32` and `ImageI32`
    /// return the internal little-endian 4-byte scalar representation. `One`
    /// packs pixels eight per byte, most-significant bit first.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization or mode-specific byte packing
    /// fails.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn tobytes_formatted(&self, mode: Mode) -> Result<Vec<u8>, PilError> {
        self.tobytes_mode(mode)
    }

    /// Returns public image bytes using Pillow's raw encoder arguments.
    ///
    /// `BGR` and `BGRA` preserve channel width while exchanging red and blue;
    /// raw `RGBA` from an RGB image appends Pillow's opaque filler alpha.
    /// Other encoder names or raw modes retain the ordinary mode byte layout.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization or mode-specific byte packing
    /// fails.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn tobytes_encoded(
        &self,
        mode: Mode,
        encoder_name: &str,
        args: &[String],
    ) -> Result<Vec<u8>, PilError> {
        if encoder_name != "raw" {
            return Err(PilError::IOError(format!(
                "encoder {encoder_name} not available"
            )));
        }
        let pillow_mode = mode.pillow_name().unwrap_or("unknown");
        let raw_mode = args.first().map(String::as_str).unwrap_or(pillow_mode);
        let mode_supports_raw = raw_mode == pillow_mode
            || (mode == Mode::ImageRgb8 && matches!(raw_mode, "BGR" | "RGBA"))
            || (mode == Mode::ImageRgba8 && raw_mode == "BGRA");
        if !mode_supports_raw {
            return Err(PilError::ValueError(format!(
                "No packer found from {pillow_mode} to {raw_mode}"
            )));
        }
        // Pillow's default Image.tobytes() path uses the image's current mode
        // without a raw-mode override. Keep that public route on the canonical
        // core entry point; explicit raw modes still use the packer below.
        if args.is_empty() && self.mode_identity()? == mode {
            return self.tobytes();
        }
        let mut data = self.tobytes_formatted(mode)?;
        if mode == Mode::ImageRgb8 && raw_mode == "RGBA" {
            let expanded_len = (data.len() / 3)
                .checked_mul(4)
                .ok_or_else(|| PilError::OverflowError("raw RGBA output size overflow".into()))?;
            let mut expanded = try_vec_with_capacity(expanded_len)?;
            for pixel in data.chunks_exact(3) {
                expanded.extend_from_slice(pixel);
                expanded.push(255);
            }
            data = expanded;
        }
        match args.first().map(String::as_str) {
            Some("BGRA") => {
                for pixel in data.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
            }
            Some("BGR") => {
                for pixel in data.chunks_exact_mut(3) {
                    pixel.swap(0, 2);
                }
            }
            _ => {}
        }
        Ok(data)
    }

    /// Returns an owned byte view using Pillow's raw encoder arguments.
    ///
    /// Native default raw layouts share immutable materialized storage, so a
    /// binding can copy directly into its host byte object without an
    /// intermediate buffer. Packed bits, palette indices, endian conversion,
    /// LAB's centered chroma carrier, and explicit encoder arguments retain
    /// [`Image::tobytes_encoded`]'s packing behavior. The view remains valid
    /// after this image is changed or dropped; host bindings must still copy
    /// it for independent byte objects.
    ///
    /// # Errors
    ///
    /// Returns the same materialization and packing errors as
    /// [`Image::tobytes_encoded`].
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn tobytes_encoded_shared(
        &self,
        mode: Mode,
        encoder_name: &str,
        args: &[String],
    ) -> Result<impl AsRef<[u8]> + Send + Sync + 'static + use<>, PilError> {
        if encoder_name != "raw"
            || !args.is_empty()
            || matches!(self, Image::Paletted(_))
            || mode == Mode::One
            || mode == Mode::ImageLab8
            || (is_l16_identity(mode)
                && cfg!(target_endian = "big") != l16_identity_uses_big_endian(mode))
        {
            return self
                .tobytes_encoded(mode, encoder_name, args)
                .map(ImageByteExport::Packed);
        }

        // The default encoder checks the image mode before materialization,
        // even when a binding supplies a different mode override. For every
        // remaining override, tobytes_formatted exposes the storage unchanged.
        self.mode_identity()?;
        self.materialized_shared().map(ImageByteExport::Shared)
    }
}

impl Image {
    /// Converts the image to X11 bitmap (`XBM`) source bytes.
    ///
    /// Mode `"1"` treats any non-zero pixel as white. Other modes are rejected,
    /// matching Pillow's `not a bitmap` contract.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when mode detection, materialization, or output
    /// allocation fails.
    // VERIFY: source=reviewed@2026-12-10; allocation=fallible-direct-output; parity=pending; benchmark=pending
    pub fn tobitmap(&self) -> Result<Vec<u8>, PilError> {
        if self.mode_identity()? != crate::raster::Mode::One {
            return Err(PilError::ValueError("not a bitmap".to_owned()));
        }
        let img = self.materialized_shared()?;
        let gray_fallback = (img.mode() != Mode::One).then(|| img.to_luma8());
        let (w, h) = img.dimensions();
        let pixels = gray_fallback
            .as_ref()
            .map_or(img.as_bytes(), |gray| gray.as_raw().as_slice());
        let row_bytes = w.div_ceil(8) as usize;
        let packed_len = row_bytes
            .checked_mul(h as usize)
            .ok_or_else(|| PilError::MemoryError("bitmap size overflowed".into()))?;
        let mut bits = try_vec_with_capacity(packed_len)?;
        bits.resize(packed_len, 0);
        for y in 0..h {
            for x in 0..w {
                let v = pixels[(y as usize) * (w as usize) + x as usize];
                // The mode check above makes this an `Image` mode "1" path:
                // Pillow stores any non-zero source value as a set bit.
                let is_white = v != 0;
                if is_white {
                    // PIL XBM: 1 = white, 0 = black; LSB = leftmost pixel
                    let byte_idx = (x / 8) as usize;
                    let bit_idx = x % 8;
                    bits[(y as usize) * row_bytes + byte_idx] |= 1u8 << bit_idx;
                }
            }
        }
        // PIL tobitmap format: XBM C source, 15 hex values per line
        const WIDTH_PREFIX: &[u8] = b"#define image_width ";
        const HEIGHT_PREFIX: &[u8] = b"#define image_height ";
        const BITS_PREFIX: &[u8] = b"static char image_bits[] = {\n";
        const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
        let line_count = bits.len().div_ceil(15);
        let body_capacity = bits
            .len()
            .checked_mul(4)
            .and_then(|length| length.checked_add(bits.len().saturating_sub(1)))
            .and_then(|length| length.checked_add(line_count))
            .ok_or_else(|| PilError::MemoryError("XBM output size overflowed".into()))?;
        let header_capacity =
            WIDTH_PREFIX.len() + 10 + 1 + HEIGHT_PREFIX.len() + 10 + 1 + BITS_PREFIX.len();
        let output_capacity = header_capacity
            .checked_add(body_capacity)
            .and_then(|length| length.checked_add(2))
            .ok_or_else(|| PilError::MemoryError("XBM output size overflowed".into()))?;
        let mut xbm = try_vec_with_capacity(output_capacity)?;
        xbm.extend_from_slice(WIDTH_PREFIX);
        append_decimal_u32(&mut xbm, w);
        xbm.push(b'\n');
        xbm.extend_from_slice(HEIGHT_PREFIX);
        append_decimal_u32(&mut xbm, h);
        xbm.push(b'\n');
        xbm.extend_from_slice(BITS_PREFIX);
        for (line_index, chunk) in bits.chunks(15).enumerate() {
            for (index, byte) in chunk.iter().enumerate() {
                if index > 0 {
                    xbm.push(b',');
                }
                xbm.extend_from_slice(b"0x");
                xbm.push(HEX_DIGITS[usize::from(*byte >> 4)]);
                xbm.push(HEX_DIGITS[usize::from(*byte & 0x0f)]);
            }
            if line_index + 1 < line_count {
                xbm.push(b',');
            }
            xbm.push(b'\n');
        }
        xbm.extend_from_slice(b"};");
        Ok(xbm)
    }
}
