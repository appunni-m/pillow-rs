//! Pillow-owned translation between codec images and exact raster identities.

use image_slash_star::{
    ColorType as CodecColorType, Decoded, DecodedImage, ImageMode as CodecImageMode,
    Mode as CodecMode,
};

use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::error::PilError;
use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{
    ColorType, DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, Mode, RgbImage, RgbaImage,
};

/// Translates the header-selected codec identity into Pillow's raster identity.
///
/// The codec selects mode while inspecting headers; this exhaustive boundary
/// translation keeps raster ownership and pixel semantics in Pillow.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(super) const fn raster_mode_from_codec_mode(mode: CodecMode) -> Mode {
    match mode {
        CodecMode::One => Mode::One,
        CodecMode::ImageLuma8 => Mode::ImageLuma8,
        CodecMode::ImageLumaA8 => Mode::ImageLumaA8,
        // NO_PILLOW_SUPPORT: Pillow 12.2 does not open associated-LA TIFF.
        CodecMode::ImageLaPremultiplied8 => Mode::ImageLaPremultiplied8,
        CodecMode::ImagePalette8 => Mode::ImagePalette8,
        CodecMode::ImagePaletteAlpha8 => Mode::ImagePaletteAlpha8,
        CodecMode::ImageRgb8 => Mode::ImageRgb8,
        // TODO(pillow-rs#3ptb): verify TIFF associated-alpha RGBA after the
        // codec selects Mode from decoded transfer semantics. Its contiguous
        // and compressed paths unassociate samples; raw separate uncompressed
        // input retains them. Do not infer the raster identity here.
        CodecMode::ImageRgba8 => Mode::ImageRgba8,
        CodecMode::ImageRgbPremultiplied8 => Mode::ImageRgbPremultiplied8,
        CodecMode::ImageRgbx8 => Mode::ImageRgbx8,
        CodecMode::ImageCmyk8 => Mode::ImageCmyk8,
        CodecMode::ImageYCbCr8 => Mode::ImageYCbCr8,
        CodecMode::ImageLab8 => Mode::ImageLab8,
        CodecMode::ImageHsv8 => Mode::ImageHsv8,
        CodecMode::ImageI32 => Mode::ImageI32,
        CodecMode::ImageF32 => Mode::ImageF32,
        CodecMode::ImageI16 => Mode::ImageI16,
        CodecMode::ImageI16L => Mode::ImageI16L,
        CodecMode::ImageI16B => Mode::ImageI16B,
        CodecMode::ImageI16N => Mode::ImageI16N,
        CodecMode::ImageLumaA16 => Mode::ImageLumaA16,
        CodecMode::ImageRgb16 => Mode::ImageRgb16,
        CodecMode::ImageRgba16 => Mode::ImageRgba16,
        CodecMode::ImageRgb32F => Mode::ImageRgb32F,
        CodecMode::ImageRgba32F => Mode::ImageRgba32F,
    }
}

/// Maps codec storage metadata to the legacy Pillow spelling used by GPU input.
///
/// This fallback is not an operation mode identity; Pillow-owned decoded
/// rasters use [`Mode`] translated from the codec header instead.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
#[cfg(feature = "gpu")]
pub(super) const fn pillow_spelling_from_codec_image_mode(mode: CodecImageMode) -> &'static str {
    match mode {
        CodecImageMode::L1 => "1",
        CodecImageMode::P8 => "P",
        CodecImageMode::L8 => "L",
        CodecImageMode::La8 | CodecImageMode::La16 => "LA",
        CodecImageMode::Rgb8 | CodecImageMode::Rgb16 | CodecImageMode::Rgb32F => "RGB",
        CodecImageMode::Rgba8 | CodecImageMode::Rgba16 | CodecImageMode::Rgba32F => "RGBA",
        CodecImageMode::Cmyk8 => "CMYK",
        CodecImageMode::L16 => "I;16",
        CodecImageMode::F32 => "F",
        CodecImageMode::I32 => "I",
        _ => "unknown",
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn little_endian_u16_samples(bytes: &[u8]) -> Result<Vec<u16>, PilError> {
    let mut samples = try_vec_with_capacity(bytes.len() / 2)?;
    for sample in bytes.chunks_exact(2) {
        samples.push(u16::from_le_bytes([sample[0], sample[1]]));
    }
    Ok(samples)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn native_f32_samples(bytes: &[u8]) -> Result<Vec<f32>, PilError> {
    let mut samples = try_vec_with_capacity(bytes.len() / 4)?;
    for sample in bytes.chunks_exact(4) {
        samples.push(f32::from_ne_bytes([
            sample[0], sample[1], sample[2], sample[3],
        ]));
    }
    Ok(samples)
}

/// Expands decoded mode-1 rows without treating row padding as image pixels.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn decode_mode1(content: &DecodedImage) -> Result<DynamicImage, PilError> {
    let width = usize::try_from(content.width)
        .map_err(|_| PilError::DimensionError("bilevel width exceeds address space".into()))?;
    let height = usize::try_from(content.height)
        .map_err(|_| PilError::DimensionError("bilevel height exceeds address space".into()))?;
    let pixel_count = width
        .checked_mul(height)
        .ok_or_else(|| PilError::DimensionError("bilevel pixel count overflows".into()))?;
    let row_bytes = width.div_ceil(8);
    let packed_len = row_bytes
        .checked_mul(height)
        .ok_or_else(|| PilError::DimensionError("packed bilevel image size overflows".into()))?;
    if content.pixels.len() != packed_len {
        return Err(PilError::DimensionError(
            "invalid packed bilevel buffer".into(),
        ));
    }
    if row_bytes == 0 {
        return GrayImage::from_raw(content.width, content.height, Vec::new())
            .map(DynamicImage::One)
            .ok_or_else(|| PilError::DimensionError("invalid packed bilevel buffer".to_owned()));
    }

    let mut unpacked = try_vec_with_capacity(pixel_count)?;
    for row in content.pixels.chunks_exact(row_bytes) {
        for x in 0..width {
            let bit = (row[x / 8] >> (7 - (x % 8))) & 1;
            unpacked.push(if bit == 0 { 0 } else { 255 });
        }
    }
    GrayImage::from_raw(content.width, content.height, unpacked)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::DimensionError("invalid packed bilevel buffer".to_owned()))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn raster_to_decoded(image: DynamicImage) -> Result<DecodedImage, PilError> {
    let width = image.width();
    let height = image.height();
    match image {
        DynamicImage::One(image) => {
            let packed = pack_one_samples(&image)?;
            Ok(DecodedImage::with_mode(
                width,
                height,
                packed,
                CodecImageMode::L1,
            ))
        }
        DynamicImage::ImageI32(image) => Ok(DecodedImage::with_mode(
            width,
            height,
            image.into_raw(),
            CodecImageMode::I32,
        )),
        DynamicImage::ImageF32(image) => Ok(DecodedImage::with_mode(
            width,
            height,
            image.into_raw(),
            CodecImageMode::F32,
        )),
        DynamicImage::ImageI16(image)
        | DynamicImage::ImageI16L(image)
        | DynamicImage::ImageI16B(image)
        | DynamicImage::ImageI16N(image) => Ok(DecodedImage::new(
            width,
            height,
            little_endian_u16_bytes(image.as_raw())?,
            CodecColorType::L16,
        )),
        DynamicImage::ImageLumaA16(image) => Ok(DecodedImage::new(
            width,
            height,
            little_endian_u16_bytes(image.as_raw())?,
            CodecColorType::La16,
        )),
        DynamicImage::ImageRgb16(image) => Ok(DecodedImage::new(
            width,
            height,
            little_endian_u16_bytes(image.as_raw())?,
            CodecColorType::Rgb16,
        )),
        DynamicImage::ImageRgba16(image) => Ok(DecodedImage::new(
            width,
            height,
            little_endian_u16_bytes(image.as_raw())?,
            CodecColorType::Rgba16,
        )),
        image => {
            // TODO(image-slash-star#9h5w): add exact codec transfer mappings
            // for PA (palette indices, per-pixel alpha, and palette alpha),
            // premultiplied alpha, RGBX, and three-byte color spaces. Start
            // with PA × TIFF and PA × PNG, defining each format's output,
            // metadata, and fault contract in the codec. The generic LA
            // mapping cannot preserve PA identity. I;16L/B/N also need
            // identity/transfer-byte-order cases: the current L16 ColorType
            // path collapses them to I;16. Append new mode/format cases to the
            // shared list. image-slash-star owns the
            // encoder; this adapter must still translate Pillow's internal
            // carrier bytes to codec transfer bytes, including LAB's centered
            // A/B samples, without sharing Pillow's Mode type with the codec.
            // TODO(pillow-rs#3ptb): update this adapter when those codec
            // contracts land and verify Pillow-visible output and errors.
            Ok(DecodedImage::new(
                width,
                height,
                try_copy_slice(image.as_bytes())?,
                codec_color_type(image.color()),
            ))
        }
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn little_endian_u16_bytes(samples: &[u16]) -> Result<Vec<u8>, PilError> {
    let byte_len = samples
        .len()
        .checked_mul(2)
        .ok_or_else(|| PilError::DimensionError("16-bit image byte size overflows".into()))?;
    let mut bytes = try_vec_with_capacity(byte_len)?;
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(bytes)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn pack_one_samples(image: &crate::raster::GrayImage) -> Result<Vec<u8>, PilError> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    let row_bytes = width.div_ceil(8);
    let packed_len = row_bytes
        .checked_mul(height)
        .ok_or_else(|| PilError::DimensionError("packed bilevel image size overflows".into()))?;
    let mut packed = try_vec_with_capacity(packed_len)?;
    packed.resize(packed_len, 0);
    if width == 0 {
        return Ok(packed);
    }
    for (index, &sample) in image.as_raw().iter().enumerate() {
        if sample == 0 {
            continue;
        }
        let y = index / width;
        let x = index % width;
        packed[y * row_bytes + x / 8] |= 1 << (7 - x % 8);
    }
    Ok(packed)
}

fn codec_color_type(color: ColorType) -> CodecColorType {
    match color {
        ColorType::L8 => CodecColorType::L8,
        ColorType::La8 => CodecColorType::La8,
        ColorType::Rgb8 => CodecColorType::Rgb8,
        ColorType::Rgba8 => CodecColorType::Rgba8,
        ColorType::Cmyk8 => CodecColorType::Cmyk8,
        ColorType::L16 => CodecColorType::L16,
        ColorType::La16 => CodecColorType::La16,
        ColorType::Rgb16 => CodecColorType::Rgb16,
        ColorType::Rgba16 => CodecColorType::Rgba16,
        ColorType::Rgb32F => CodecColorType::Rgb32F,
        ColorType::Rgba32F => CodecColorType::Rgba32F,
        ColorType::L32F => CodecColorType::L32F,
        ColorType::L32I => CodecColorType::L32I,
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn decoded_pixels_to_raster(d: &DecodedImage) -> Result<Option<DynamicImage>, PilError> {
    if d.mode != d.color.into() || d.palette.is_some() {
        return Ok(None);
    }
    let img = match d.color {
        CodecColorType::L8 => {
            let Some(image) = GrayImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageLuma8(image)
        }
        CodecColorType::La8 => {
            let Some(image) =
                GrayAlphaImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageLumaA8(image)
        }
        CodecColorType::Rgb8 => {
            let Some(image) = RgbImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageRgb8(image)
        }
        CodecColorType::Rgba8 => {
            let Some(image) = RgbaImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageRgba8(image)
        }
        CodecColorType::Cmyk8 => {
            let Some(image) = RgbaImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageCmyk8(image)
        }
        CodecColorType::L16 => {
            let u16_data = little_endian_u16_samples(&d.pixels)?;
            let Some(image) = ImageBuffer::from_raw(d.width, d.height, u16_data) else {
                return Ok(None);
            };
            DynamicImage::ImageI16(image)
        }
        CodecColorType::La16 => {
            let u16_data = little_endian_u16_samples(&d.pixels)?;
            let Some(image) = ImageBuffer::from_raw(d.width, d.height, u16_data) else {
                return Ok(None);
            };
            DynamicImage::ImageLumaA16(image)
        }
        CodecColorType::Rgb16 => {
            let u16_data = little_endian_u16_samples(&d.pixels)?;
            let Some(image) = ImageBuffer::from_raw(d.width, d.height, u16_data) else {
                return Ok(None);
            };
            DynamicImage::ImageRgb16(image)
        }
        CodecColorType::Rgba16 => {
            let u16_data = little_endian_u16_samples(&d.pixels)?;
            let Some(image) = ImageBuffer::from_raw(d.width, d.height, u16_data) else {
                return Ok(None);
            };
            DynamicImage::ImageRgba16(image)
        }
        CodecColorType::Rgb32F => {
            let f32_data = native_f32_samples(&d.pixels)?;
            let Some(image) = ImageBuffer::from_raw(d.width, d.height, f32_data) else {
                return Ok(None);
            };
            DynamicImage::ImageRgb32F(image)
        }
        CodecColorType::Rgba32F => {
            let f32_data = native_f32_samples(&d.pixels)?;
            let Some(image) = ImageBuffer::from_raw(d.width, d.height, f32_data) else {
                return Ok(None);
            };
            DynamicImage::ImageRgba32F(image)
        }
        CodecColorType::L32F => {
            let Some(image) = RgbaImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageF32(image)
        }
        CodecColorType::L32I => {
            let Some(image) = RgbaImage::from_raw(d.width, d.height, try_copy_slice(&d.pixels)?)
            else {
                return Ok(None);
            };
            DynamicImage::ImageI32(image)
        }
        _ => return Ok(None),
    };
    Ok(Some(img))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(super) fn decoded_to_dynamic(
    decoded: &Decoded<DecodedImage>,
    expected_codec_mode: CodecImageMode,
    header_mode: Mode,
) -> Result<DynamicImage, PilError> {
    let content = &decoded.content;
    if content.mode != expected_codec_mode {
        return Err(PilError::InternalError(format!(
            "encoded header mode {expected_codec_mode:?} differs from decoded mode {:?}",
            content.mode
        )));
    }
    let image = match content.mode {
        CodecImageMode::P8 => crate::raster::GrayImage::from_raw(
            content.width,
            content.height,
            try_copy_slice(&content.pixels)?,
        )
        .map(DynamicImage::ImagePalette8)
        .ok_or_else(|| PilError::DimensionError("invalid indexed buffer".to_owned())),
        CodecImageMode::L1 => decode_mode1(content),
        CodecImageMode::Cmyk8 => crate::raster::RgbaImage::from_raw(
            content.width,
            content.height,
            try_copy_slice(&content.pixels)?,
        )
        .map(DynamicImage::ImageCmyk8)
        .ok_or_else(|| PilError::DimensionError("invalid four-byte buffer".to_owned())),
        CodecImageMode::F32 => crate::raster::RgbaImage::from_raw(
            content.width,
            content.height,
            try_copy_slice(&content.pixels)?,
        )
        .map(DynamicImage::ImageF32)
        .ok_or_else(|| PilError::DimensionError("invalid four-byte buffer".to_owned())),
        CodecImageMode::I32 => crate::raster::RgbaImage::from_raw(
            content.width,
            content.height,
            try_copy_slice(&content.pixels)?,
        )
        .map(DynamicImage::ImageI32)
        .ok_or_else(|| PilError::DimensionError("invalid four-byte buffer".to_owned())),
        mode => decoded_pixels_to_raster(content)?
            .ok_or_else(|| PilError::ValueError(format!("unsupported decoded mode {mode:?}"))),
    }?;
    // Codec transfer layouts can be less specific than Pillow identity. Keep
    // the header-selected mode while reusing the decoded carrier, then apply
    // any Pillow-owned representation transform at this boundary.
    let mut image = retag_decoded_image(image, header_mode)?;
    if let DynamicImage::ImageLab8(buffer) = &mut image {
        for pixel in buffer.pixels_mut() {
            // Codec bytes use Pillow's unsigned LAB channels; CPU strategies
            // retain the established centered A/B carrier representation.
            super::lab_carrier::shift_packed_chroma(&mut pixel.0);
        }
    }
    attach_decoded_hidden_lanes(&mut image, header_mode)?;
    Ok(image)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn attach_decoded_hidden_lanes(
    image: &mut DynamicImage,
    mode: Mode,
) -> Result<(), PilError> {
    let pixel_count = (image.width() as usize)
        .checked_mul(image.height() as usize)
        .ok_or_else(|| PilError::DimensionError("physical pixel lane count overflows".into()))?;
    let attached = match (mode, image) {
        (Mode::ImageLumaA8, DynamicImage::ImageLumaA8(buffer))
        | (Mode::ImageLaPremultiplied8, DynamicImage::ImageLaPremultiplied8(buffer))
        | (Mode::ImagePaletteAlpha8, DynamicImage::ImagePaletteAlpha8(buffer)) => {
            let lane_bytes = pixel_count
                .checked_mul(2)
                .ok_or_else(|| PilError::DimensionError("decoded LA lane size overflows".into()))?;
            let mut values = try_vec_with_capacity(lane_bytes)?;
            for pixel in buffer.pixels() {
                values.extend_from_slice(&[pixel.0[0], pixel.0[0]]);
            }
            let lanes = HiddenPixelLanes::per_pixel(2, pixel_count, values)
                .ok_or_else(|| PilError::InternalError("invalid decoded LA lane layout".into()))?;
            buffer.replace_hidden_pixel_lanes(Some(lanes))
        }
        (Mode::ImageRgb8, DynamicImage::ImageRgb8(buffer))
        | (Mode::ImageYCbCr8, DynamicImage::ImageYCbCr8(buffer))
        | (Mode::ImageLab8, DynamicImage::ImageLab8(buffer))
        | (Mode::ImageHsv8, DynamicImage::ImageHsv8(buffer)) => {
            let lanes = HiddenPixelLanes::constant(1, pixel_count, [u8::MAX, 0])
                .ok_or_else(|| PilError::InternalError("invalid decoded RGB lane layout".into()))?;
            buffer.replace_hidden_pixel_lanes(Some(lanes))
        }
        _ => return Ok(()),
    };
    if !attached {
        return Err(PilError::InternalError(
            "decoded mode did not match its physical pixel layout".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn retag_decoded_image(image: DynamicImage, header_mode: Mode) -> Result<DynamicImage, PilError> {
    if image.mode() == header_mode {
        return Ok(image);
    }
    let image = match (header_mode, image) {
        (Mode::ImageLaPremultiplied8, DynamicImage::ImageLumaA8(image)) => {
            DynamicImage::ImageLaPremultiplied8(image)
        }
        (Mode::ImagePaletteAlpha8, DynamicImage::ImageLumaA8(image)) => {
            DynamicImage::ImagePaletteAlpha8(image)
        }
        (Mode::ImageRgbPremultiplied8, DynamicImage::ImageRgba8(image)) => {
            DynamicImage::ImageRgbPremultiplied8(image)
        }
        (Mode::ImageRgbx8, DynamicImage::ImageRgba8(image)) => DynamicImage::ImageRgbx8(image),
        (Mode::ImageYCbCr8, DynamicImage::ImageRgb8(image)) => DynamicImage::ImageYCbCr8(image),
        (Mode::ImageLab8, DynamicImage::ImageRgb8(image)) => DynamicImage::ImageLab8(image),
        (Mode::ImageHsv8, DynamicImage::ImageRgb8(image)) => DynamicImage::ImageHsv8(image),
        (Mode::ImageI16L, DynamicImage::ImageI16(image)) => DynamicImage::ImageI16L(image),
        (Mode::ImageI16B, DynamicImage::ImageI16(image)) => DynamicImage::ImageI16B(image),
        (Mode::ImageI16N, DynamicImage::ImageI16(image)) => DynamicImage::ImageI16N(image),
        (header_mode, _) => {
            return Err(PilError::InternalError(format!(
                "encoded header mode {header_mode:?} does not match decoded pixel storage"
            )));
        }
    };
    Ok(image)
}
