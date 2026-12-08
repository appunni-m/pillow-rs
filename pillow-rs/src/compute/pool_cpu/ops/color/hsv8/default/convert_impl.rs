//! Direct destination kernels from native H, S, V samples.

use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, Luma, LumaA, Mode, RgbImage, Rgba, RgbaImage,
};

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbImage,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::rgb_samples_to_binary(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2])),
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source
                .pixels()
                .map(|pixel| crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2])),
        );
    }
    match target {
        Mode::ImageLuma8 => luma(source).map(DynamicImage::ImageLuma8),
        Mode::ImageLaPremultiplied8 | Mode::ImageRgbPremultiplied8 => {
            crate::compute::pool_cpu::ops::color::helpers::convert::premultiplied::from_rgb_samples(
                source.width(),
                source.height(),
                source
                    .pixels()
                    .map(|pixel| crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2])),
                target,
            )
        }
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_luma8_samples(
                source.width(),
                source.height(),
                target,
                source.pixels().map(|pixel| {
                    let [red, green, blue] =
                        crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
                    crate::color::rgb_to_luma_u8(red, green, blue)
                }),
            )
        }
        Mode::ImageLumaA8 => luma_alpha(source).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => rgb(source).map(DynamicImage::ImageRgb8),
        Mode::ImageRgbx8 => rgbx(source).map(DynamicImage::ImageRgbx8),
        Mode::ImageRgba8 => rgba(source).map(DynamicImage::ImageRgba8),
        Mode::ImageCmyk8 => cmyk(source).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => ycbcr(source).map(DynamicImage::ImageYCbCr8),
        Mode::ImageI32 => to_i32(source).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(source).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// HSV palette output uses Pillow's RGB-derived colors; map native HSV samples
// directly into the requested palette representation.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbImage,
    target: Mode,
    dither: Option<DitherMethod>,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    if !matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let metadata = if target == Mode::ImagePaletteAlpha8 {
        super::super::super::ops::ConvertWrapperMetadata::ExifOnly
    } else {
        super::super::super::ops::ConvertWrapperMetadata::Drop
    };
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::web_palette_from_pixels(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2])),
        !matches!(dither, Some(DitherMethod::None)),
        target,
        metadata,
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn luma(source: &RgbImage) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = Luma([crate::color::rgb_to_luma_u8(red, green, blue)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha(source: &RgbImage) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        let luma = crate::color::rgb_to_luma_u8(red, green, blue);
        *destination = LumaA([luma, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rgb(source: &RgbImage) -> Result<RgbImage, PilError> {
    crate::color::hsv_buffer_to_rgb(source)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rgba(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = Rgba([red, green, blue, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rgbx(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = Rgba([red, green, blue, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn cmyk(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = Rgba([u8::MAX - red, u8::MAX - green, u8::MAX - blue, 0]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn ycbcr(source: &RgbImage) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_ycbcr(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2])),
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_i32(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_f32(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}
