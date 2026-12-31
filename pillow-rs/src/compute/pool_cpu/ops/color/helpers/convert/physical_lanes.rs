//! Physical-lane compatibility for compact RGB-family Convert results.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::helpers::bytes::hidden_lanes::default_hidden_pixel_lanes;
use crate::error::PilError;
use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode, RgbImage};

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn preserve_compact_rgb_lane(
    source: &RgbImage,
    target: Mode,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    if !uses_rgb_family_storage(target) {
        return Ok(());
    }
    replace_target_lanes(
        target,
        output,
        source
            .hidden_pixel_lanes()
            .map(HiddenPixelLanes::try_clone)
            .transpose()?,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
// TODO(pillow-rs#3ptb): include the public LA→RGBA→LAB composition and the
// direct typed LA→LAB strategy in frozen output and route/fallback receipts.
pub(crate) fn preserve_luma_alpha_lane(
    source: &GrayAlphaImage,
    target: Mode,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    if !carries_luma_alpha_lane(target) {
        return Ok(());
    }
    // Pillow's public LA→LAB route promotes LA to RGBA, then ImageCms copies
    // the auxiliary alpha lane into LAB output. The public composition carries
    // it through RGBA; this helper also preserves it for direct typed LA→LAB.
    // RGB and HSV retain LA alpha in their compact fourth byte as well.
    preserve_target_lane_values(
        target,
        source.width(),
        source.height(),
        source.pixels().map(|pixel| pixel[1]),
        output,
    )?;
    Ok(())
}

/// Carries the input X/A byte through Pillow's LAB, YCbCr, and HSV conversions.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn preserve_fourth_byte(
    source: &[u8],
    width: u32,
    height: u32,
    target: Mode,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    if !carries_fourth_byte_to_color_space_target(target) {
        return Ok(());
    }

    let dimensions = CheckedDims::new_allow_empty(width, height, 4)?;
    let input = source.get(..dimensions.total_bytes()).ok_or_else(|| {
        PilError::InternalError("Convert source did not contain all four-byte pixels".into())
    })?;
    preserve_target_lane_values(
        target,
        width,
        height,
        input.chunks_exact(4).map(|pixel| pixel[3]),
        output,
    )?;
    Ok(())
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn preserve_target_lane_values(
    target: Mode,
    width: u32,
    height: u32,
    lane_values: impl IntoIterator<Item = u8>,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    if !uses_rgb_family_storage(target) {
        return Ok(());
    }
    let dimensions = CheckedDims::new_allow_empty(width, height, 1)?;
    let pixel_count = dimensions.total_pixels();
    let expected = default_hidden_pixel_lanes(target, 0)
        .ok_or_else(|| PilError::InternalError("Convert target has no omitted byte".into()))?[0];
    let mut values = lane_values.into_iter();
    let mut first = None;
    let mut differs_from_default = false;
    let mut varying = None;
    for index in 0..pixel_count {
        let value = values.next().ok_or_else(|| {
            PilError::InternalError("Convert physical-lane source was truncated".into())
        })?;
        differs_from_default |= value != expected;
        match first {
            None => first = Some(value),
            Some(initial) if varying.is_none() && value != initial => {
                let mut per_pixel = try_buffer_with_capacity(pixel_count)?;
                per_pixel.resize(index, initial);
                per_pixel.push(value);
                varying = Some(per_pixel);
            }
            Some(_) => {
                if let Some(per_pixel) = &mut varying {
                    per_pixel.push(value);
                }
            }
        }
    }
    if values.next().is_some() {
        return Err(PilError::InternalError(
            "Convert physical-lane source exceeded its image extent".into(),
        ));
    }
    let lanes = if !differs_from_default {
        None
    } else if let Some(values) = varying {
        Some(
            HiddenPixelLanes::per_pixel(1, pixel_count, values).ok_or_else(|| {
                PilError::InternalError("Convert physical-lane extent was invalid".into())
            })?,
        )
    } else {
        let value = first.ok_or_else(|| {
            PilError::InternalError("Convert physical-lane source was unexpectedly empty".into())
        })?;
        Some(
            HiddenPixelLanes::constant(1, pixel_count, [value, 0]).ok_or_else(|| {
                PilError::InternalError("Convert physical-lane extent was invalid".into())
            })?,
        )
    };
    replace_target_lanes(target, output, lanes)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn uses_rgb_family_storage(target: Mode) -> bool {
    matches!(
        target,
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageLab8 | Mode::ImageHsv8
    )
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn carries_fourth_byte_to_color_space_target(target: Mode) -> bool {
    matches!(
        target,
        Mode::ImageLab8 | Mode::ImageYCbCr8 | Mode::ImageHsv8
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn carries_luma_alpha_lane(target: Mode) -> bool {
    matches!(target, Mode::ImageRgb8 | Mode::ImageLab8 | Mode::ImageHsv8)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn replace_target_lanes(
    target: Mode,
    output: &mut DynamicImage,
    lanes: Option<HiddenPixelLanes>,
) -> Result<(), PilError> {
    let has_expected_mode = matches!(
        (target, &*output),
        (Mode::ImageRgb8, DynamicImage::ImageRgb8(_))
            | (Mode::ImageYCbCr8, DynamicImage::ImageYCbCr8(_))
            | (Mode::ImageLab8, DynamicImage::ImageLab8(_))
            | (Mode::ImageHsv8, DynamicImage::ImageHsv8(_))
    );
    if !has_expected_mode {
        return Err(PilError::InternalError(
            "Convert physical-lane output did not match its target mode".into(),
        ));
    }
    if !output.replace_hidden_pixel_lanes(lanes) {
        return Err(PilError::InternalError(
            "Convert physical-lane output did not match its target extent".into(),
        ));
    }
    Ok(())
}
