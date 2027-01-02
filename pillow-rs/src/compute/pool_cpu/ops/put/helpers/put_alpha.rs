//! Typed dependencies and original scalar alpha-insertion loops.

use crate::error::PilError;
use crate::raster::{
    GrayAlphaImage, GrayImage, ImageBuffer, Luma, LumaA, Mode, Pixel, Rgb, Rgb32FImage, RgbImage,
    Rgba, Rgba32FImage, RgbaImage,
};

pub(crate) struct AlphaInput<'a, P: Pixel> {
    pub(crate) image: &'a crate::raster::ImageBuffer<P, Vec<P::Subpixel>>,
    pub(crate) alpha: u8,
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn facts<P: Pixel>(
    input: &AlphaInput<'_, P>,
) -> crate::compute::registry::support::StrategyInputs {
    crate::compute::registry::support::StrategyInputs {
        width: input.image.width(),
        height: input.image.height(),
        byte_len: Some(std::mem::size_of_val(input.image.as_raw().as_slice())),
        palette: crate::compute::registry::support::PaletteKnowledge::Absent,
        request: crate::compute::registry::support::RequestFacts::Unspecified,
    }
}

/// Counts logical pixels for a valid typed image, excluding backing suffixes.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
pub(crate) fn logical_pixel_count(width: u32, height: u32) -> usize {
    (width as usize) * (height as usize)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn luma_constant(
    luma: &GrayImage,
    alpha: u8,
    output_mode: Mode,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(luma.width(), luma.height())?;
    for (destination, source) in output.pixels_mut().zip(luma.pixels()) {
        destination[0] = source[0];
        destination[1] = alpha;
    }
    set_default_alpha_output_hidden_lanes(&mut output, output_mode)?;
    Ok(output)
}

/// Leaves LA/PA omitted lanes on their canonical mode fallback.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn set_default_alpha_output_hidden_lanes(
    output: &mut GrayAlphaImage,
    output_mode: Mode,
) -> Result<(), PilError> {
    if !matches!(output_mode, Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::InternalError(
            "PutAlpha omitted lanes require an LA or PA output mode".into(),
        ));
    }
    if !output.replace_hidden_pixel_lanes(None) {
        return Err(PilError::InternalError(
            "PutAlpha default physical lanes did not match its extent".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/packed-la-putalpha; allocation=fallible; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
pub(crate) fn replace_luma_alpha(
    source: &GrayAlphaImage,
    alpha: u8,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = source.try_clone_owned()?;
    let hidden_lanes = output.take_hidden_pixel_lanes();
    let pixel_count = logical_pixel_count(output.width(), output.height());
    let bytes = output.as_mut();
    let alpha_word = u64::from_ne_bytes([0, alpha, 0, alpha, 0, alpha, 0, alpha]);
    let luma_mask = u64::from_ne_bytes([255, 0, 255, 0, 255, 0, 255, 0]);
    let mut blocks = bytes[..pixel_count * 2].chunks_exact_mut(8);
    for block in &mut blocks {
        let value = u64::from_ne_bytes((&*block).try_into().expect("eight-byte block"));
        block.copy_from_slice(&((value & luma_mask) | alpha_word).to_ne_bytes());
    }
    for pixel in blocks.into_remainder().chunks_exact_mut(2) {
        pixel[1] = alpha;
    }
    // Pillow updates only the alpha band in its four-byte LA-family storage.
    // The compact Rust carrier omits the two intervening physical lanes.
    let lanes_restored = output.replace_hidden_pixel_lanes(hidden_lanes);
    debug_assert!(lanes_restored);
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-02/default-rgb-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
pub(crate) fn rgb_constant(rgb: &RgbImage, alpha: u8) -> Result<RgbaImage, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(rgb.width(), rgb.height(), 4)?;
    let mut output = crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity(
        dimensions.total_bytes(),
    )?;
    output.extend(
        rgb.as_raw()
            .chunks_exact(3)
            .take(dimensions.total_pixels())
            .flat_map(|source| [source[0], source[1], source[2], alpha]),
    );
    RgbaImage::from_raw(rgb.width(), rgb.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB PutAlpha output shape mismatch".into()))
}

// VERIFY: source=reviewed@2027-01-02/packed-rgba-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
pub(crate) fn replace_rgba_alpha(mut rgba: RgbaImage, alpha: u8) -> RgbaImage {
    let pixel_count = logical_pixel_count(rgba.width(), rgba.height());
    let bytes = rgba.as_mut();
    let alpha_word = u64::from_ne_bytes([0, 0, 0, alpha, 0, 0, 0, alpha]);
    let color_mask = u64::from_ne_bytes([255, 255, 255, 0, 255, 255, 255, 0]);
    let mut blocks = bytes[..pixel_count * 4].chunks_exact_mut(8);
    for block in &mut blocks {
        let value = u64::from_ne_bytes((&*block).try_into().expect("eight-byte block"));
        block.copy_from_slice(&((value & color_mask) | alpha_word).to_ne_bytes());
    }
    for pixel in blocks.into_remainder().chunks_exact_mut(4) {
        pixel[3] = alpha;
    }
    rgba
}

#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn alpha_u8_to_u16(alpha: u8) -> u16 {
    u16::from(alpha) * 257
}

#[inline]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn alpha_u8_to_f32(alpha: u8) -> f32 {
    f32::from(alpha) / 255.0
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn luma16_with_alpha(
    image: &ImageBuffer<Luma<u16>, Vec<u16>>,
    alpha: u16,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    for (destination, source) in output.pixels_mut().zip(image.pixels()) {
        *destination = LumaA([source[0], alpha]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_luma_alpha16(
    image: &ImageBuffer<LumaA<u16>, Vec<u16>>,
    alpha: u16,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    let mut output = image.try_clone_owned()?;
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for pixel in output.pixels_mut().take(pixel_count) {
        pixel[1] = alpha;
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgb16_with_alpha(
    image: &ImageBuffer<Rgb<u16>, Vec<u16>>,
    alpha: u16,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    for (destination, source) in output.pixels_mut().zip(image.pixels()) {
        *destination = Rgba([source[0], source[1], source[2], alpha]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgba16_with_alpha(
    image: &ImageBuffer<Rgba<u16>, Vec<u16>>,
    alpha: u16,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    let mut output = image.try_clone_owned()?;
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for pixel in output.pixels_mut().take(pixel_count) {
        pixel[3] = alpha;
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgb32f_with_alpha(image: &Rgb32FImage, alpha: f32) -> Result<Rgba32FImage, PilError> {
    let mut output = Rgba32FImage::try_new(image.width(), image.height())?;
    for (destination, source) in output.pixels_mut().zip(image.pixels()) {
        *destination = Rgba([source[0], source[1], source[2], alpha]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgba32f_with_alpha(
    image: &Rgba32FImage,
    alpha: f32,
) -> Result<Rgba32FImage, PilError> {
    let mut output = image.try_clone_owned()?;
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for pixel in output.pixels_mut().take(pixel_count) {
        pixel[3] = alpha;
    }
    Ok(output)
}
