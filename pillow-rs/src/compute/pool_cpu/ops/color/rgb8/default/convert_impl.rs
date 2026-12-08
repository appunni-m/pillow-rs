//! Serial RGB8 source conversions over the native triplet samples.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbImage,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::rgb_samples_to_binary(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| [pixel[0], pixel[1], pixel[2]]),
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible-target-allocations; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source.pixels().map(|pixel| [pixel[0], pixel[1], pixel[2]]),
        );
    }
    match target {
        Mode::ImageLuma8 => {
            let kernel =
                crate::compute::pool_cpu::ops::grayscale::rgb8::default::grayscale_impl::prepare(
                    source,
                )?;
            crate::compute::pool_cpu::ops::grayscale::rgb8::default::grayscale_impl::execute(kernel)
                .map(DynamicImage::ImageLuma8)
        }
        // Keep the RGB→L luma buffer before constructing LA.
        Mode::ImageLumaA8 => convert_luma_alpha_from_rgb(source),
        // Pillow's RGB-to-La route emits opaque premultiplied luma-alpha.
        Mode::ImageLaPremultiplied8 => convert_luma_alpha_direct_to_la(source),
        // Pillow stores RGB's rounded 8-bit luma in each typed I;16 sample.
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(
                source.width(),
                source.height(),
                3,
            )?;
            if source.as_raw().len() != dimensions.total_bytes() {
                return Err(PilError::InternalError(
                    "RGB Convert source storage did not match its dimensions".into(),
                ));
            }
            crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_luma8_samples(
                source.width(),
                source.height(),
                target,
                source
                    .as_raw()
                    .chunks_exact(3)
                    .map(|pixel| crate::color::grayscale_rgb_pixel(pixel, 32768)),
            )
        }
        Mode::ImageRgba8 => Ok(DynamicImage::ImageRgba8(rgb_to_opaque_four_byte(source)?)),
        // Pillow's RGB-to-RGBa route adds opaque alpha to the RGB samples.
        Mode::ImageRgbPremultiplied8 => Ok(DynamicImage::ImageRgbPremultiplied8(
            rgb_to_opaque_four_byte(source)?,
        )),
        // RGBX is Pillow-defined; append its required opaque padding byte.
        Mode::ImageRgbx8 => Ok(DynamicImage::ImageRgbx8(rgb_to_opaque_four_byte(source)?)),
        Mode::ImageCmyk8 => Ok(DynamicImage::ImageCmyk8(crate::color::rgb_to_cmyk_inverse(
            source,
        )?)),
        Mode::ImageYCbCr8 => Ok(DynamicImage::ImageYCbCr8(
            crate::color::rgb_buffer_to_ycbcr(source)?,
        )),
        Mode::ImageHsv8 => Ok(DynamicImage::ImageHsv8(crate::color::rgb_buffer_to_hsv(
            source,
        )?)),
        Mode::ImageI32 => {
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb8(source)
        }
        Mode::ImageF32 => {
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb8(source)
        }
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// TODO(pillow-rs#3ptb): freeze RGB8-to-P/PA palette pixels, palette bytes,
// wrapper metadata, dither faults, and allocation-failure contracts.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbImage,
    target: Mode,
    dither: Option<DitherMethod>,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    if !matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let dither = !matches!(dither, Some(DitherMethod::None));
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::web_palette_from_rgb_samples(
        source.width(),
        source.height(),
        source.as_raw(),
        dither,
        target,
        |_| u8::MAX,
        super::super::super::ops::ConvertWrapperMetadata::PreserveSource,
    )
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible-propagated; parity=pending; benchmark=pending
fn convert_luma_alpha_from_rgb(source: &RgbImage) -> Result<DynamicImage, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let luma = crate::color::grayscale_rgb_bytes::<3>(source.as_raw(), dimensions, 32768)?;
    if luma.capacity() != 0 {
        crate::compute::record_pipeline_allocation(luma.capacity());
    }

    let mut bytes = try_buffer_with_capacity(output_dimensions.total_bytes())?;
    for sample in luma {
        bytes.extend_from_slice(&[sample, u8::MAX]);
    }
    if bytes.len() != output_dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGB Convert luma-alpha output shape mismatch".into(),
        ));
    }
    if bytes.capacity() != 0 {
        crate::compute::record_pipeline_allocation(bytes.capacity());
    }
    let output =
        GrayAlphaImage::from_raw(source.width(), source.height(), bytes).ok_or_else(|| {
            PilError::InternalError("RGB Convert luma-alpha output shape mismatch".into())
        })?;
    Ok(DynamicImage::ImageLumaA8(output))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn convert_luma_alpha_direct_to_la(source: &RgbImage) -> Result<DynamicImage, PilError> {
    let source_dims =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let output_dims =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    if source.as_raw().len() != source_dims.total_bytes() {
        return Err(PilError::InternalError(
            "RGB Convert source storage did not match its dimensions".into(),
        ));
    }

    let mut bytes = try_buffer_with_capacity(output_dims.total_bytes())?;
    for pixel in source
        .as_raw()
        .chunks_exact(3)
        .take(source_dims.total_pixels())
    {
        bytes.extend_from_slice(&[
            crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2]),
            u8::MAX,
        ]);
    }
    if bytes.len() != output_dims.total_bytes() {
        return Err(PilError::InternalError(
            "RGB Convert luma-alpha output shape mismatch".into(),
        ));
    }
    if bytes.capacity() != 0 {
        crate::compute::record_pipeline_allocation(bytes.capacity());
    }
    let output =
        GrayAlphaImage::from_raw(source.width(), source.height(), bytes).ok_or_else(|| {
            PilError::InternalError("RGB Convert luma-alpha output shape mismatch".into())
        })?;

    Ok(DynamicImage::ImageLaPremultiplied8(output))
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rgb_to_opaque_four_byte(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = Rgba([pixel[0], pixel[1], pixel[2], u8::MAX]);
    }
    Ok(output)
}
