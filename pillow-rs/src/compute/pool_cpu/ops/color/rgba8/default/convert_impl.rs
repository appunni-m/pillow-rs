//! Direct conversions from straight RGBA samples.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    dither: Option<&crate::pipeline::DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::rgb_samples_to_binary(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| [pixel[0], pixel[1], pixel[2]]),
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source.pixels().map(|pixel| [pixel[0], pixel[1], pixel[2]]),
        );
    }
    let (width, height) = source.dimensions();
    match target {
        Mode::ImageLuma8 => {
            let kernel =
                crate::compute::pool_cpu::ops::grayscale::rgba8::default::grayscale_impl::prepare(
                    source,
                )?;
            crate::compute::pool_cpu::ops::grayscale::rgba8::default::grayscale_impl::execute(
                kernel,
            )
            .map(DynamicImage::ImageLuma8)
        }
        Mode::ImageLumaA8 => execute_luma_a8_target(source),
        Mode::ImageLaPremultiplied8 => execute_la_premultiplied8_target(source),
        Mode::ImageRgb8 => execute_rgb8_target(source),
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_luma8_samples(
                width,
                height,
                target,
                source
                    .pixels()
                    .map(|pixel| crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2])),
            )
        }
        Mode::ImageRgbPremultiplied8 => execute_rgb_premultiplied8_target(source),
        Mode::ImageRgbx8 => execute_rgbx8_target(source),
        Mode::ImageCmyk8 => execute_cmyk8_target(source),
        Mode::ImageYCbCr8 => crate::color::rgb_bytes_to_ycbcr::<4>(source.as_raw(), width, height)
            .map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => crate::color::rgb_bytes_to_hsv::<4>(source.as_raw(), width, height)
            .map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => Ok(DynamicImage::ImageI32(scalar_i32(source)?)),
        Mode::ImageF32 => Ok(DynamicImage::ImageF32(scalar_f32(source)?)),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
fn execute_luma_a8_target(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (width, height) = source.dimensions();
    let mut output = GrayAlphaImage::try_new(width, height)?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let luma = crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2]);
        *destination = LumaA([luma, pixel[3]]);
    }
    Ok(DynamicImage::ImageLumaA8(output))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
fn execute_la_premultiplied8_target(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (width, height) = source.dimensions();
    let mut output = GrayAlphaImage::try_new(width, height)?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let luma = crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2]);
        // Pillow retries RGBA→La through RGB and emits opaque alpha.
        *destination = LumaA([luma, u8::MAX]);
    }
    Ok(DynamicImage::ImageLaPremultiplied8(output))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
fn execute_rgb8_target(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb([pixel[0], pixel[1], pixel[2]]);
    }
    Ok(DynamicImage::ImageRgb8(output))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
fn execute_rgb_premultiplied8_target(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (width, height) = source.dimensions();
    let mut output = RgbaImage::try_new(width, height)?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
                pixel[0], pixel[3],
            ),
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
                pixel[1], pixel[3],
            ),
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
                pixel[2], pixel[3],
            ),
            pixel[3],
        ]);
    }
    Ok(DynamicImage::ImageRgbPremultiplied8(output))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
fn execute_rgbx8_target(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([pixel[0], pixel[1], pixel[2], u8::MAX]);
    }
    Ok(DynamicImage::ImageRgbx8(output))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-direct-output; parity=pending; benchmark=pending
fn execute_cmyk8_target(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([
            u8::MAX.wrapping_sub(pixel[0]),
            u8::MAX.wrapping_sub(pixel[1]),
            u8::MAX.wrapping_sub(pixel[2]),
            0,
        ]);
    }
    Ok(DynamicImage::ImageCmyk8(output))
}

// VERIFY: source=reviewed@2026-12-06; allocation=staging-fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbaImage,
    target: Mode,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    if !matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let width = source.width();
    let height = source.height();
    if target == Mode::ImagePalette8 {
        let (indices, palette, palette_alpha) =
            crate::compute::pool_cpu::helpers::quantization::quantize_rgba_samples(
                source.as_raw(),
                width,
                height,
                256,
            )?;
        return crate::compute::pool_cpu::ops::color::helpers::convert::palette::palette_index_output(
            width,
            height,
            indices,
            palette,
            Some(palette_alpha),
            super::super::super::ops::ConvertWrapperMetadata::Drop,
        );
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    let rgb_length = pixel_count
        .checked_mul(3)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    let rgba_length = pixel_count
        .checked_mul(4)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    let input = source
        .as_raw()
        .get(..rgba_length)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    // Pillow's RGBA-to-PA route median-cuts RGB samples and merges the
    // original alpha afterward; quantizing RGBA changes observable indices.
    let mut rgb_samples = try_buffer_with_capacity(rgb_length)?;
    for pixel in input.chunks_exact(4) {
        rgb_samples.extend_from_slice(&pixel[..3]);
    }
    let (indices, palette) =
        crate::compute::pool_cpu::helpers::quantization::median_cut_quantize_rgb(
            &rgb_samples,
            256,
        )?;
    let palette_length = palette
        .len()
        .checked_mul(3)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    let mut palette_bytes = try_buffer_with_capacity(palette_length)?;
    for color in palette {
        palette_bytes.extend_from_slice(&color);
    }
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::palette_alpha_output(
        width,
        height,
        indices,
        palette_bytes,
        |position| input[position * 4 + 3],
        super::super::super::ops::ConvertWrapperMetadata::ExifOnly,
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn scalar_i32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                pixel[0], pixel[1], pixel[2],
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn scalar_f32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                pixel[0], pixel[1], pixel[2],
            ),
        );
    }
    Ok(output)
}
