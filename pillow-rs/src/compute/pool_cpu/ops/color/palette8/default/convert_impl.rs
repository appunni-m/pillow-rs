//! Direct destination kernels from native palette indices.

use crate::compute::registry::support::PaletteInput;
use crate::error::PilError;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, Luma, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage,
};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &GrayImage,
    palette: PaletteInput<'_>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::palette_indices_to_binary(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| pixel[0]),
        palette,
    )
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    palette: PaletteInput<'_>,
    target: Mode,
) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        // Pillow promotes P to RGBA before its LAB transform; retain that
        // palette alpha in LAB's omitted physical byte.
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
            source
                .pixels()
                .map(|index| crate::compute::pool_cpu::ops::color::helpers::convert::palette::alpha(index[0], palette)),
            &mut output,
        )?;
        return Ok(output);
    }
    // P-to-RGB sets its hidden lane opaque; P-to-RGBX shares P-to-RGBA and
    // retains palette alpha. YCbCr and HSV also use opaque padding internally.
    match target {
        Mode::ImageLuma8 => luma(source, palette).map(DynamicImage::ImageLuma8),
        Mode::ImageLumaA8 => luma_alpha(source, palette).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => rgb(source, palette).map(DynamicImage::ImageRgb8),
        Mode::ImageRgbx8 => rgbx(source, palette).map(DynamicImage::ImageRgbx8),
        Mode::ImageRgba8 => rgba(source, palette).map(DynamicImage::ImageRgba8),
        Mode::ImageCmyk8 => cmyk(source, palette).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => ycbcr(source, palette).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => hsv(source, palette).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(source, palette).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(source, palette).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &GrayImage,
    palette: PaletteInput<'_>,
    target: Mode,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    if target != Mode::ImagePaletteAlpha8 {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let alpha = crate::compute::pool_cpu::ops::color::helpers::convert::palette::alpha(
            index[0], palette,
        );
        *destination = LumaA([index[0], alpha]);
    }
    Ok(super::super::super::ops::PreparedConvertOutput {
        image: DynamicImage::ImagePaletteAlpha8(output),
        palette: palette
            .rgb
            .map(crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes)
            .transpose()?,
        palette_alpha: None,
        wrapper_metadata: Some(super::super::super::ops::ConvertWrapperMetadata::ExifOnly),
    })
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn luma(source: &GrayImage, palette: PaletteInput<'_>) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            );
        *destination = Luma([crate::color::rgb_to_luma_u8(red, green, blue)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha(source: &GrayImage, palette: PaletteInput<'_>) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            );
        let luma = crate::color::rgb_to_luma_u8(red, green, blue);
        let alpha = crate::compute::pool_cpu::ops::color::helpers::convert::palette::alpha(
            index[0], palette,
        );
        *destination = LumaA([luma, alpha]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgb(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb(
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgba(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let color = crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
            index[0], palette,
        );
        let alpha = crate::compute::pool_cpu::ops::color::helpers::convert::palette::alpha(
            index[0], palette,
        );
        *destination = Rgba([color[0], color[1], color[2], alpha]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgbx(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let color = crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
            index[0], palette,
        );
        let padding = crate::compute::pool_cpu::ops::color::helpers::convert::palette::alpha(
            index[0], palette,
        );
        *destination = Rgba([color[0], color[1], color[2], padding]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn cmyk(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba(crate::compute::pool_cpu::helpers::palette::cmyk(
            index[0], palette,
        ));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn ycbcr(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_ycbcr(
        source.width(),
        source.height(),
        source.pixels().map(|index| {
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            )
        }),
    )
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn hsv(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbImage, PilError> {
    crate::color::rgb_pixels_to_hsv(
        source.width(),
        source.height(),
        source.pixels().map(|index| {
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            )
        }),
    )
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn to_i32(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            );
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn to_f32(source: &GrayImage, palette: PaletteInput<'_>) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, index) in output.pixels_mut().zip(source.pixels()) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(
                index[0], palette,
            );
        *destination = Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                red, green, blue,
            ),
        );
    }
    Ok(output)
}
