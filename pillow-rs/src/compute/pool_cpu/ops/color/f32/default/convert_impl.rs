//! Direct conversions from little-endian 32-bit float F samples.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    dither: Option<&crate::pipeline::DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::gray_stream_to_binary(
        source.width(),
        source.height(),
        source
            .pixels()
            .map(|pixel| f32::from_le_bytes(pixel.0).clamp(0.0, 255.0) as u8),
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source.pixels().map(|pixel| {
                let value = sample(pixel.0);
                [value; 3]
            }),
        );
    }
    match target {
        Mode::ImageLuma8 => {
            crate::compute::pool_cpu::ops::grayscale::f32::default::grayscale_impl::execute(source)
                .map(DynamicImage::ImageLuma8)
        }
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            // Pillow falls back through F→L→I;16*. Fuse the L byte projection
            // and widening directly into the typed u16 output.
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_u16_samples(
                source.width(),
                source.height(),
                target,
                source.pixels().map(|pixel| u16::from(sample(pixel.0))),
            )
        }
        Mode::ImageLumaA8 => luma_alpha(source).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => rgb(source).map(DynamicImage::ImageRgb8),
        Mode::ImageRgba8 => rgba(source).map(DynamicImage::ImageRgba8),
        // RGBX uses the existing scalar→RGB values and an opaque padding byte.
        Mode::ImageRgbx8 => rgba(source).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => cmyk(source).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => ycbcr(source).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => hsv(source).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(source).map(DynamicImage::ImageI32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha(source: &RgbaImage) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = LumaA([sample(pixel.0), u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn rgb(source: &RgbaImage) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let value = sample(pixel.0);
        *destination = Rgb([value, value, value]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn rgba(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let value = sample(pixel.0);
        *destination = Rgba([value, value, value, u8::MAX]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn cmyk(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([0, 0, 0, u8::MAX.wrapping_sub(sample(pixel.0))]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn ycbcr(source: &RgbaImage) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb([sample(pixel.0), 128, 128]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn hsv(source: &RgbaImage) -> Result<RgbImage, PilError> {
    let mut output = RgbImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgb([0, 0, sample(pixel.0)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn to_i32(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        // NO_PILLOW_SUPPORT: Pillow's C float-to-int cast has no portable
        // result for NaN, infinities, or values outside the i32 range. Rust's
        // cast defines deterministic truncation, saturation, and NaN-to-zero.
        // TODO(pillow-rs#3ptb): freeze
        // `f32_to_i32_conversion_target_output_cases` and record Default and
        // requested-architecture fallback receipts in the CPU matrix.
        let value = f32::from_le_bytes(pixel.0) as i32;
        *destination = Rgba(value.to_le_bytes());
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
// Pillow falls back through F→L before its single-band L→P/PA palette path.
// That route preserves the L samples as indices, so fuse the byte projection.
pub(crate) fn execute_palette_target(
    source: &RgbaImage,
    target: Mode,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    let indices = match target {
        Mode::ImagePalette8 => {
            crate::compute::pool_cpu::ops::grayscale::f32::default::grayscale_impl::execute(source)?
        }
        Mode::ImagePaletteAlpha8 => {
            let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
            for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
                *destination = LumaA([sample(pixel.0), u8::MAX]);
            }
            return Ok(super::super::super::ops::PreparedConvertOutput {
                image: DynamicImage::ImagePaletteAlpha8(output),
                palette: Some(
                    crate::compute::pool_cpu::helpers::quantization::identity_grayscale_palette()?,
                ),
                palette_alpha: None,
                wrapper_metadata: Some(super::super::super::ops::ConvertWrapperMetadata::ExifOnly),
            });
        }
        _ => return Err(PilError::ValueError("image has wrong mode".into())),
    };
    Ok(super::super::super::ops::PreparedConvertOutput {
        image: DynamicImage::ImagePalette8(indices),
        palette: Some(
            crate::compute::pool_cpu::helpers::quantization::identity_grayscale_palette()?,
        ),
        palette_alpha: None,
        wrapper_metadata: Some(super::super::super::ops::ConvertWrapperMetadata::Drop),
    })
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline]
fn sample(bytes: [u8; 4]) -> u8 {
    // NO_PILLOW_SUPPORT: Pillow's F-to-L cast has no defined result for NaN;
    // Rust deterministically maps it to zero. Finite samples use Pillow's
    // clamp-to-byte-range then truncate rule.
    f32::from_le_bytes(bytes).clamp(0.0, 255.0) as u8
}
