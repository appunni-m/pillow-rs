//! Direct byte-luma source conversions shared by One and L mode strategies.

use crate::error::PilError;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage,
};

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute<I>(
    width: u32,
    height: u32,
    target: Mode,
    samples: I,
) -> Result<DynamicImage, PilError>
where
    I: Iterator<Item = u8>,
{
    match target {
        Mode::ImageLuma8 => to_luma8(width, height, samples).map(DynamicImage::ImageLuma8),
        Mode::ImageLumaA8 => to_luma_a8(width, height, samples).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => to_rgb8(width, height, samples).map(DynamicImage::ImageRgb8),
        Mode::ImageRgba8 => to_rgba8(width, height, samples).map(DynamicImage::ImageRgba8),
        Mode::ImageRgbx8 => to_rgbx8(width, height, samples).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => to_cmyk8(width, height, samples).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => to_ycbcr8(width, height, samples).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => to_hsv8(width, height, samples).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(width, height, samples).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(width, height, samples).map(DynamicImage::ImageF32),
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            super::luma16::from_luma8_samples(width, height, target, samples)
        }
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target<I>(
    width: u32,
    height: u32,
    target: Mode,
    samples: I,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError>
where
    I: Iterator<Item = u8>,
{
    let identity_palette =
        crate::compute::pool_cpu::helpers::quantization::identity_grayscale_palette()?;
    match target {
        Mode::ImagePalette8 => {
            let indices = to_luma8(width, height, samples)?;
            Ok(super::super::super::ops::PreparedConvertOutput {
                image: DynamicImage::ImagePalette8(indices),
                palette: Some(identity_palette),
                palette_alpha: None,
                wrapper_metadata: Some(
                    super::super::super::ops::ConvertWrapperMetadata::PreserveSource,
                ),
            })
        }
        Mode::ImagePaletteAlpha8 => {
            let mut output = GrayAlphaImage::try_new(width, height)?;
            for (destination, sample) in output.pixels_mut().zip(samples) {
                *destination = LumaA([sample, u8::MAX]);
            }
            Ok(super::super::super::ops::PreparedConvertOutput {
                image: DynamicImage::ImagePaletteAlpha8(output),
                palette: Some(identity_palette),
                palette_alpha: None,
                wrapper_metadata: Some(super::super::super::ops::ConvertWrapperMetadata::ExifOnly),
            })
        }
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_luma8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        pixel[0] = sample;
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_luma_a8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = LumaA([sample, 255]);
    }
    if output.as_raw().capacity() != 0 {
        crate::compute::record_pipeline_allocation(output.as_raw().capacity());
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_rgb8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgb([sample, sample, sample]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_rgba8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgba([sample, sample, sample, 255]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_rgbx8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgba([sample, sample, sample, 255]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_cmyk8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgba([0, 0, 0, 255u8.wrapping_sub(sample)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_ycbcr8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgb([sample, 128, 128]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_hsv8<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgb([0, 0, sample]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_i32<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgba(i32::from(sample).to_le_bytes());
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_f32<I: Iterator<Item = u8>>(
    width: u32,
    height: u32,
    samples: I,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(width, height)?;
    for (pixel, sample) in output.pixels_mut().zip(samples) {
        *pixel = Rgba(f32::from(sample).to_le_bytes());
    }
    Ok(output)
}
