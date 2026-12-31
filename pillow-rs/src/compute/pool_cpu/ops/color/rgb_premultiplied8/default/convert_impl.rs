//! Direct conversions from premultiplied RGBa samples.

use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, GrayAlphaImage, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    let mut output = crate::raster::GrayImage::try_new(source.width(), source.height())?;
    if matches!(dither, Some(DitherMethod::None)) {
        for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
            let [red, green, blue] = straight_rgb(pixel);
            let luma = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
            destination[0] = if luma >= 128_000 { u8::MAX } else { 0 };
        }
    } else {
        crate::compute::pool_cpu::ops::color::helpers::convert::binary::diffuse_rgb_samples(
            source.pixels().map(straight_rgb),
            &mut output,
        )?;
    }
    Ok(DynamicImage::One(output))
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source.pixels().map(straight_rgb),
        );
    }
    let (width, height) = source.dimensions();
    match target {
        Mode::ImageLuma8 => {
            let kernel = crate::compute::pool_cpu::ops::grayscale::rgb_premultiplied8::default::grayscale_impl::prepare(source)?;
            crate::compute::pool_cpu::ops::grayscale::rgb_premultiplied8::default::grayscale_impl::execute(kernel)
                .map(DynamicImage::ImageLuma8)
        }
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_luma8_samples(
                width,
                height,
                target,
                source.pixels().map(|pixel| {
                    let red = crate::compute::pool_cpu::ops::color::helpers::convert::pixel::unpremultiply_byte(
                        pixel[0], pixel[3],
                    );
                    let green = crate::compute::pool_cpu::ops::color::helpers::convert::pixel::unpremultiply_byte(
                        pixel[1], pixel[3],
                    );
                    let blue = crate::compute::pool_cpu::ops::color::helpers::convert::pixel::unpremultiply_byte(
                        pixel[2], pixel[3],
                    );
                    crate::color::rgb_to_luma_u8(red, green, blue)
                }),
            )
        }
        Mode::ImageLumaA8 => {
            let mut output = GrayAlphaImage::try_new(width, height)?;
            for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
                let [red, green, blue] = straight_rgb(pixel);
                let luma = crate::color::rgb_to_luma_u8(red, green, blue);
                *destination = LumaA([luma, u8::MAX]);
            }
            Ok(DynamicImage::ImageLumaA8(output))
        }
        Mode::ImageLaPremultiplied8 => {
            let mut output = GrayAlphaImage::try_new(width, height)?;
            for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
                let red = unpremultiply(pixel[0], pixel[3]);
                let green = unpremultiply(pixel[1], pixel[3]);
                let blue = unpremultiply(pixel[2], pixel[3]);
                *destination = LumaA([
                    crate::color::rgb_to_luma_u8(red, green, blue),
                    u8::MAX,
                ]);
            }
            Ok(DynamicImage::ImageLaPremultiplied8(output))
        }
        // Pillow unpremultiplies color and emits opaque RGB padding when alpha is dropped.
        Mode::ImageRgb8 => {
            let mut output = RgbImage::try_new(width, height)?;
            for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
                *destination = Rgb([
                    unpremultiply(pixel[0], pixel[3]),
                    unpremultiply(pixel[1], pixel[3]),
                    unpremultiply(pixel[2], pixel[3]),
                ]);
            }
            Ok(DynamicImage::ImageRgb8(output))
        }
        Mode::ImageRgba8 => unpremultiply_rgba(source, false).map(DynamicImage::ImageRgba8),
        Mode::ImageRgbx8 => unpremultiply_rgba(source, true).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => rgb_to_cmyk(source).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => crate::color::rgb_pixels_to_ycbcr(
            width,
            height,
            source.pixels().map(straight_rgb),
        )
        .map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => crate::color::rgb_pixels_to_hsv(
            width,
            height,
            source.pixels().map(straight_rgb),
        )
        .map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => scalar_i32(source).map(DynamicImage::ImageI32),
        Mode::ImageF32 => scalar_f32(source).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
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
    // Pillow's palette strategy consumes RGBa's stored color lanes directly;
    // PA output receives opaque per-pixel alpha.
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::web_palette_from_pixels(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| [pixel[0], pixel[1], pixel[2]]),
        !matches!(dither, Some(DitherMethod::None)),
        target,
        metadata,
    )
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn unpremultiply_rgba(source: &RgbaImage, opaque_alpha: bool) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([
            unpremultiply(pixel[0], pixel[3]),
            unpremultiply(pixel[1], pixel[3]),
            unpremultiply(pixel[2], pixel[3]),
            if opaque_alpha { u8::MAX } else { pixel[3] },
        ]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn rgb_to_cmyk(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = straight_rgb(pixel);
        *destination = Rgba([
            u8::MAX.wrapping_sub(red),
            u8::MAX.wrapping_sub(green),
            u8::MAX.wrapping_sub(blue),
            0,
        ]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn scalar_i32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = straight_rgb(pixel);
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn scalar_f32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = straight_rgb(pixel);
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline]
fn unpremultiply(value: u8, alpha: u8) -> u8 {
    crate::compute::pool_cpu::ops::color::helpers::convert::pixel::unpremultiply_byte(value, alpha)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline]
fn straight_rgb(pixel: &Rgba<u8>) -> [u8; 3] {
    [
        unpremultiply(pixel[0], pixel[3]),
        unpremultiply(pixel[1], pixel[3]),
        unpremultiply(pixel[2], pixel[3]),
    ]
}
