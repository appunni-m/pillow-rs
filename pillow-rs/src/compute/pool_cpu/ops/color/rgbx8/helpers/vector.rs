//! Shared native RGBX conversions selected by SSE2 or NEON context.

use crate::compute::pool_cpu::ops::color::helpers::convert::native_rgb;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    match target {
        Mode::ImageRgb8 => convert_rgb(source),
        Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8 => convert_luma_alpha(source, target),
        Mode::ImageRgba8 | Mode::ImageRgbPremultiplied8 => convert_rgba(source, target),
        Mode::ImageCmyk8 => convert_cmyk(source),
        Mode::ImageYCbCr8 => convert_ycbcr(source),
        Mode::ImageHsv8 => convert_hsv(source),
        Mode::ImageI32 => convert_i32(source),
        Mode::ImageF32 => convert_f32(source),
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared RGBX vector target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn convert_rgb(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (output, blocks, allocation) =
        crate::compute::pool_cpu::ops::color::helpers::convert::four_byte_layout::drop_fourth_byte(
            source, "RGBX",
        )?;
    record_vector_output(blocks, allocation);
    Ok(DynamicImage::ImageRgb8(output))
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn convert_luma_alpha(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    let (output, blocks, allocation) =
        crate::compute::pool_cpu::ops::color::rgba8::helpers::luma_alpha::execute::<true>(source)?;
    record_vector_output(blocks, allocation);
    match target {
        Mode::ImageLumaA8 => Ok(DynamicImage::ImageLumaA8(output)),
        // Pillow's public Image.convert normalizes RGBX through RGB for La.
        Mode::ImageLaPremultiplied8 => Ok(DynamicImage::ImageLaPremultiplied8(output)),
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared RGBX luma-alpha target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn convert_rgba(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    let output =
        crate::compute::pool_cpu::ops::color::rgba8::helpers::opaque_padding::execute(source)?;
    match target {
        Mode::ImageRgba8 => Ok(DynamicImage::ImageRgba8(output)),
        // Pillow's public Image.convert normalizes RGBX through RGB for RGBa.
        Mode::ImageRgbPremultiplied8 => Ok(DynamicImage::ImageRgbPremultiplied8(output)),
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared RGBX four-byte target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn convert_cmyk(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (bytes, blocks) = native_rgb::to_cmyk::<4, false>(
        source.as_raw(),
        source.width(),
        source.height(),
        Mode::ImageRgbx8,
    )?;
    let allocation = bytes.capacity();
    let output = RgbaImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("RGBX Convert CMYK output shape mismatch".into()))?;
    record_vector_output(blocks, allocation);
    Ok(DynamicImage::ImageCmyk8(output))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn convert_ycbcr(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (bytes, blocks) = native_rgb::to_ycbcr::<4, false>(
        source.as_raw(),
        source.width(),
        source.height(),
        Mode::ImageRgbx8,
    )?;
    let allocation = bytes.capacity();
    let output = RgbImage::from_raw(source.width(), source.height(), bytes).ok_or_else(|| {
        PilError::InternalError("RGBX Convert YCbCr output shape mismatch".into())
    })?;
    record_vector_output(blocks, allocation);
    Ok(DynamicImage::ImageYCbCr8(output))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn convert_hsv(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (bytes, blocks) = native_rgb::to_hsv::<4, false>(
        source.as_raw(),
        source.width(),
        source.height(),
        Mode::ImageRgbx8,
    )?;
    let allocation = bytes.capacity();
    let output = RgbImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("RGBX Convert HSV output shape mismatch".into()))?;
    record_vector_output(blocks, allocation);
    Ok(DynamicImage::ImageHsv8(output))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn convert_i32(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (bytes, blocks) = native_rgb::to_i32::<4, false>(
        source.as_raw(),
        source.width(),
        source.height(),
        Mode::ImageRgbx8,
    )?;
    let allocation = bytes.capacity();
    let output = RgbaImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("RGBX Convert I output shape mismatch".into()))?;
    record_vector_output(blocks, allocation);
    Ok(DynamicImage::ImageI32(output))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn convert_f32(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let (bytes, blocks) = native_rgb::to_f32::<4, false>(
        source.as_raw(),
        source.width(),
        source.height(),
        Mode::ImageRgbx8,
    )?;
    let allocation = bytes.capacity();
    let output = RgbaImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("RGBX Convert F output shape mismatch".into()))?;
    record_vector_output(blocks, allocation);
    Ok(DynamicImage::ImageF32(output))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn record_vector_output(vector_blocks: u64, allocation_bytes: usize) {
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
    } else {
        crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
        crate::compute::record_pipeline_operation_scalar_tail(0);
        crate::compute::record_pipeline_operation_path("vector");
    }
    if allocation_bytes != 0 {
        crate::compute::record_pipeline_allocation(allocation_bytes);
    }
}
