//! Direct destination kernels from native palette indices and pixel alpha.

use crate::compute::registry::support::PaletteInput;
use crate::error::PilError;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, Luma, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage,
};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::palette_indices_to_binary(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| pixel[0]),
        palette,
    )
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
    target: Mode,
) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        // Pillow promotes PA to RGBA before its LAB transform; retain the
        // per-pixel alpha in LAB's omitted physical byte.
        let mut output =
            crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
                source.width(),
                source.height(),
                source.pixels().map(|index| {
                    crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                        index[0], palette,
                    )
                }),
            )?;
        crate::compute::pool_cpu::ops::color::helpers::convert::physical_lanes::preserve_target_lane_values(
            Mode::ImageLab8,
            source.width(),
            source.height(),
            source.pixels().map(|pixel| pixel[1]),
            &mut output,
        )?;
        return Ok(output);
    }
    // The PA-to-La/RGBa rows follow PA's RGB base mode and therefore use
    // opaque alpha. RGBX is a direct palette converter and keeps PA alpha.
    match target {
        Mode::ImageLaPremultiplied8 => {
            opaque_luma_alpha(source, palette).map(DynamicImage::ImageLaPremultiplied8)
        }
        Mode::ImageRgbPremultiplied8 => {
            opaque_rgba(source, palette).map(DynamicImage::ImageRgbPremultiplied8)
        }
        Mode::ImageLuma8 => luma(source, palette).map(DynamicImage::ImageLuma8),
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_luma8_samples(
                source.width(),
                source.height(),
                target,
                source.pixels().map(|pixel| {
                    let [red, green, blue] =
                        crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                            pixel[0], palette,
                        );
                    crate::color::rgb_to_luma_u8(red, green, blue)
                }),
            )
        }
        Mode::ImageLumaA8 => luma_alpha(source, palette).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => rgb(source, palette).map(DynamicImage::ImageRgb8),
        Mode::ImageRgba8 => rgba(source, palette).map(DynamicImage::ImageRgba8),
        Mode::ImageRgbx8 => rgba(source, palette).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => cmyk(source, palette).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => ycbcr(source, palette).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => hsv(source, palette).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(source, palette).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(source, palette).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn opaque_luma_alpha(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        let luma = crate::color::rgb_to_luma_u8(red, green, blue);
        *destination = LumaA([luma, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn opaque_rgba(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        *destination = Rgba([red, green, blue, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &GrayAlphaImage,
    target: Mode,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    if target != Mode::ImagePalette8 {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let mut output = GrayImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        destination[0] = pixel[0];
    }
    Ok(super::super::super::ops::PreparedConvertOutput {
        image: DynamicImage::ImagePalette8(output),
        palette: None,
        palette_alpha: None,
        wrapper_metadata: Some(
            super::super::super::ops::ConvertWrapperMetadata::PreserveSourceLoaded,
        ),
    })
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn luma(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        *destination = Luma([crate::color::rgb_to_luma_u8(red, green, blue)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        let luma = crate::color::rgb_to_luma_u8(red, green, blue);
        *destination = LumaA([luma, pixel[1]]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn rgb(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb(
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn rgba(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let color = crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
            pixel[0], palette,
        );
        *destination = Rgba([color[0], color[1], color[2], pixel[1]]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn cmyk(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        *destination = Rgba([u8::MAX - red, u8::MAX - green, u8::MAX - blue, 0]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn ycbcr(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_ycbcr(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| {
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            )
        }),
    )
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn hsv(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_hsv(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| {
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            )
        }),
    )
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn to_i32(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn to_f32(source: &GrayAlphaImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                pixel[0], palette,
            );
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}
