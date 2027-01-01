//! Native sample arithmetic shared by Convert's exact target strategies.

pub(crate) use crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
#[inline]
pub(crate) fn premultiply_byte(value: u8, alpha: u8) -> u8 {
    ((u16::from(value) * u16::from(alpha) + 127) / 255) as u8
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn scalar_i32_rgb8(rgb: &RgbImage) -> Result<DynamicImage, PilError> {
    let mut output = RgbaImage::try_new(rgb.width(), rgb.height())?;
    for (destination, pixel) in output.pixels_mut().zip(rgb.pixels()) {
        *destination = Rgba(scalar_i32_rgb(pixel[0], pixel[1], pixel[2]));
    }
    Ok(DynamicImage::ImageI32(output))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn scalar_i32_rgb(red: u8, green: u8, blue: u8) -> [u8; 4] {
    let value = (19_595i32 * i32::from(red)
        + 38_470i32 * i32::from(green)
        + 7_471i32 * i32::from(blue)
        + 32_768)
        >> 16;
    value.to_le_bytes()
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn scalar_f32_rgb8(rgb: &RgbImage) -> Result<DynamicImage, PilError> {
    let mut output = RgbaImage::try_new(rgb.width(), rgb.height())?;
    for (destination, pixel) in output.pixels_mut().zip(rgb.pixels()) {
        *destination = Rgba(scalar_f32_rgb(pixel[0], pixel[1], pixel[2]));
    }
    Ok(DynamicImage::ImageF32(output))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn scalar_f32_rgb(red: u8, green: u8, blue: u8) -> [u8; 4] {
    let sum = i32::from(red) * 299 + i32::from(green) * 587 + i32::from(blue) * 114;
    (sum as f32 / 1000.0_f32).to_le_bytes()
}
