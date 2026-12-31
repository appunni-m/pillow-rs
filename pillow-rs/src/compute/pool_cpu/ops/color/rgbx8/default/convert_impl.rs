//! Direct conversions from RGBX samples; the fourth byte is never alpha.

use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, GrayAlphaImage, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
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

// VERIFY: source=reviewed@2026-12-11; allocation=fallible-target-allocations; parity=pending; benchmark=pending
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
                crate::compute::pool_cpu::ops::grayscale::rgbx8::default::grayscale_impl::prepare(
                    source,
                )?;
            crate::compute::pool_cpu::ops::grayscale::rgbx8::default::grayscale_impl::execute(
                kernel,
            )
            .map(DynamicImage::ImageLuma8)
        }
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
        Mode::ImageLumaA8 => opaque_luma_alpha(source).map(DynamicImage::ImageLumaA8),
        // Pillow's public Image.convert normalizes RGBX through RGB before
        // converting to La; this computes that same result from native lanes.
        Mode::ImageLaPremultiplied8 => {
            opaque_luma_alpha(source).map(DynamicImage::ImageLaPremultiplied8)
        }
        // Pillow discards RGBX's X byte and emits opaque RGB padding.
        Mode::ImageRgb8 => {
            let mut output = RgbImage::try_new(width, height)?;
            for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
                *destination = Rgb([pixel[0], pixel[1], pixel[2]]);
            }
            Ok(DynamicImage::ImageRgb8(output))
        }
        Mode::ImageRgba8 => opaque_rgba(source).map(DynamicImage::ImageRgba8),
        // Pillow's public Image.convert normalizes RGBX through RGB before
        // converting to RGBa; opaque samples need no premultiplication work.
        Mode::ImageRgbPremultiplied8 => {
            opaque_rgba(source).map(DynamicImage::ImageRgbPremultiplied8)
        }
        Mode::ImageCmyk8 => {
            let mut output = RgbaImage::try_new(width, height)?;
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
        Mode::ImageYCbCr8 => crate::color::rgb_bytes_to_ycbcr::<4>(source.as_raw(), width, height)
            .map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => crate::color::rgb_bytes_to_hsv::<4>(source.as_raw(), width, height)
            .map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => scalar_i32(source).map(DynamicImage::ImageI32),
        Mode::ImageF32 => scalar_f32(source).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn opaque_luma_alpha(source: &RgbaImage) -> Result<GrayAlphaImage, PilError> {
    let (width, height) = source.dimensions();
    let mut output = GrayAlphaImage::try_new(width, height)?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let luma = crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2]);
        *destination = LumaA([luma, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn opaque_rgba(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let (width, height) = source.dimensions();
    let mut output = RgbaImage::try_new(width, height)?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([pixel[0], pixel[1], pixel[2], u8::MAX]);
    }
    Ok(output)
}

// RGBX's fourth lane is padding; WEB palette lookup uses RGB and writes
// fully opaque alpha for PA output.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbaImage,
    target: Mode,
    dither: Option<DitherMethod>,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    if !matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let metadata = if target == Mode::ImagePaletteAlpha8 {
        super::super::super::ops::ConvertWrapperMetadata::ExifOnly
    } else {
        super::super::super::ops::ConvertWrapperMetadata::PreserveSource
    };
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::web_palette_from_pixels(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| [pixel[0], pixel[1], pixel[2]]),
        !matches!(dither, Some(DitherMethod::None)),
        target,
        metadata,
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
