//! Direct destination kernels from native CMYK samples.

use crate::compute::pool_cpu::ops::color::helpers::convert::physical_lanes;
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage,
};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::rgb_samples_to_binary(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::cmyk_pixel_to_rgb(pixel.0)),
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source
                .pixels()
                .map(|pixel| crate::color::cmyk_pixel_to_rgb(pixel.0)),
        );
    }
    // CMYK stores C/M/Y/K, not alpha; color-space outputs synthesize opaque X.
    match target {
        Mode::ImageLuma8 => grayscale(source).map(DynamicImage::ImageLuma8),
        Mode::ImageLaPremultiplied8 | Mode::ImageRgbPremultiplied8 => {
            crate::compute::pool_cpu::ops::color::helpers::convert::premultiplied::from_rgb_samples(
                source.width(),
                source.height(),
                source
                    .pixels()
                    .map(|pixel| crate::color::cmyk_pixel_to_rgb(pixel.0)),
                target,
            )
        }
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_luma8_samples(
                source.width(),
                source.height(),
                target,
                source.pixels().map(|pixel| {
                    let [red, green, blue] = crate::color::cmyk_pixel_to_rgb(pixel.0);
                    crate::color::rgb_to_luma_u8(red, green, blue)
                }),
            )
        }
        Mode::ImageLumaA8 => luma_alpha(source).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => {
            let mut output = DynamicImage::ImageRgb8(rgb(source)?);
            // Pillow's CMYK-to-RGB writer sets its omitted physical X lane to 255.
            physical_lanes::preserve_target_lane_values(
                Mode::ImageRgb8,
                source.width(),
                source.height(),
                source.pixels().map(|_| u8::MAX),
                &mut output,
            )?;
            Ok(output)
        }
        Mode::ImageRgba8 => opaque_rgb(source).map(DynamicImage::ImageRgba8),
        // Pillow's CMYK->RGBX route uses the same RGB result and opaque byte
        // as RGBA; the output mode identity still differs.
        Mode::ImageRgbx8 => opaque_rgb(source).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => source.try_clone_owned().map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => ycbcr(source).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => hsv(source).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(source).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(source).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// CMYK palette output uses Pillow's RGB-derived colors; map native CMYK
// samples directly into the requested palette representation.
// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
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
        super::super::super::ops::ConvertWrapperMetadata::Drop
    };
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::web_palette_from_pixels(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::cmyk_pixel_to_rgb(pixel.0)),
        !matches!(dither, Some(DitherMethod::None)),
        target,
        metadata,
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn grayscale(source: &RgbaImage) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb(pixel.0);
        *destination = crate::raster::Luma([crate::color::rgb_to_luma_u8(red, green, blue)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha(source: &RgbaImage) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb(pixel.0);
        *destination = LumaA([crate::color::rgb_to_luma_u8(red, green, blue), u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgb(source: &RgbaImage) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb(crate::color::cmyk_pixel_to_rgb(pixel.0));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn opaque_rgb(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb(pixel.0);
        *destination = Rgba([red, green, blue, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn ycbcr(source: &RgbaImage) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_ycbcr(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::cmyk_pixel_to_rgb(pixel.0)),
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn hsv(source: &RgbaImage) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_hsv(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| crate::color::cmyk_pixel_to_rgb(pixel.0)),
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_i32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb(pixel.0);
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn to_f32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb(pixel.0);
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}
