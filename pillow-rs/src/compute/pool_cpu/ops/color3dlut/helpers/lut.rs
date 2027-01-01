//! Scalar Color3DLut implementation shared by its supported source modes.

use crate::error::PilError;
use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{DynamicImage, Mode, RgbImage, RgbaImage};

const PRECISION_BITS: i32 = 6;
pub(super) const SCALE_BITS: u32 = 18;
pub(super) const SCALE_MASK: u32 = (1 << SCALE_BITS) - 1;
pub(super) const SHIFT_BITS: u32 = 15;

#[inline(always)]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(super) fn table_index_3d(x: usize, y: usize, z: usize, sx: usize, sxy: usize) -> usize {
    x + y * sx + z * sxy
}

#[inline(always)]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn interpolate(a: i16, b: i16, shift: i32) -> i16 {
    let value = (i64::from(a) * i64::from((1 << SHIFT_BITS) - shift)
        + i64::from(b) * i64::from(shift))
        >> SHIFT_BITS;
    value as i16
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(super) fn prepare_table(table: &[f64]) -> Result<Vec<i16>, PilError> {
    let mut prepared = Vec::new();
    prepared
        .try_reserve_exact(table.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for value in table {
        let item = *value as f32;
        let scaled = item * ((255 << PRECISION_BITS) as f32);
        let prepared_value = if scaled >= i16::MAX as f32 - 0.5 {
            i16::MAX
        } else if scaled <= i16::MIN as f32 + 0.5 {
            i16::MIN
        } else if item < 0.0 {
            (scaled - 0.5) as i16
        } else {
            (scaled + 0.5) as i16
        };
        prepared.push(prepared_value);
    }
    Ok(prepared)
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
fn try_alpha_padding(source: &[u8], pixel_count: usize) -> Result<Vec<u8>, PilError> {
    let mut padding = Vec::new();
    padding
        .try_reserve_exact(pixel_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for pixel in source.chunks_exact(4) {
        padding.push(pixel[3]);
    }
    Ok(padding)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(super) fn color_scales(size: (usize, usize, usize)) -> [u32; 3] {
    [
        ((size.0 - 1) as f64 / 255.0 * f64::from(1 << SCALE_BITS)) as u32,
        ((size.1 - 1) as f64 / 255.0 * f64::from(1 << SCALE_BITS)) as u32,
        ((size.2 - 1) as f64 / 255.0 * f64::from(1 << SCALE_BITS)) as u32,
    ]
}

#[inline(always)]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn interpolate_channel(
    table: &[i16],
    base: usize,
    sx: usize,
    sxy: usize,
    channels: usize,
    channel: usize,
    shifts: [i32; 3],
) -> i16 {
    let left_left = interpolate(
        table[base + channel],
        table[base + channels + channel],
        shifts[0],
    );
    let left_right = interpolate(
        table[base + sx * channels + channel],
        table[base + sx * channels + channels + channel],
        shifts[0],
    );
    let left = interpolate(left_left, left_right, shifts[1]);
    let right_left = interpolate(
        table[base + sxy * channels + channel],
        table[base + sxy * channels + channels + channel],
        shifts[0],
    );
    let right_right = interpolate(
        table[base + sxy * channels + sx * channels + channel],
        table[base + sxy * channels + sx * channels + channels + channel],
        shifts[0],
    );
    let right = interpolate(right_left, right_right, shifts[1]);
    interpolate(left, right, shifts[2])
}

#[inline(always)]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(super) fn write_pixel(
    pixel: [u8; 4],
    preserve_source_fourth: bool,
    prepared: &[i16],
    size: (usize, usize, usize),
    scales: [u32; 3],
    channels: usize,
    target_channels: usize,
    output: &mut [u8],
) {
    let (sx, sy, _) = size;
    let sxy = sx * sy;
    let indices = [
        u32::from(pixel[0]) * scales[0],
        u32::from(pixel[1]) * scales[1],
        u32::from(pixel[2]) * scales[2],
    ];
    let shifts = indices.map(|index| ((SCALE_MASK & index) >> (SCALE_BITS - SHIFT_BITS)) as i32);
    let base = table_index_3d(
        (indices[0] >> SCALE_BITS) as usize,
        (indices[1] >> SCALE_BITS) as usize,
        (indices[2] >> SCALE_BITS) as usize,
        sx,
        sxy,
    ) * channels;

    for channel in 0..channels {
        let value = interpolate_channel(prepared, base, sx, sxy, channels, channel, shifts);
        output[channel] = ((i32::from(value) + (1 << (PRECISION_BITS - 1))) >> PRECISION_BITS)
            .clamp(0, 255) as u8;
    }
    if channels == 3 && target_channels == 4 {
        output[3] = if preserve_source_fourth {
            pixel[3]
        } else {
            255
        };
    }
}

/// Applies the same LUT arithmetic directly to a native three-byte raster.
///
/// Each source mode supplies its native samples as table coordinates.
// VERIFY: source=reviewed@2027-01-01/color3dlut-rgb; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_native_rgb_samples(
    image: &RgbImage,
    size: (u32, u32, u32),
    table: &[f64],
    channels: u32,
    target_mode: Mode,
) -> Result<DynamicImage, PilError> {
    let (width, height) = image.dimensions();
    let source_len = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| PilError::DimensionError("Color3DLut source size overflows".into()))?;
    let source = image
        .as_raw()
        .get(..source_len)
        .ok_or_else(|| PilError::InternalError("native Color3DLut source shape mismatch".into()))?;
    let target_channels = target_storage_channels(target_mode)?;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(width, height, target_channels as u8)?;
    let size = (size.0 as usize, size.1 as usize, size.2 as usize);
    let channels = channels as usize;
    let scales = color_scales(size);
    let prepared = prepare_table(table)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    for (source_pixel, output_pixel) in source
        .chunks_exact(3)
        .zip(output.chunks_exact_mut(target_channels))
    {
        write_pixel(
            [source_pixel[0], source_pixel[1], source_pixel[2], 255],
            false,
            &prepared,
            size,
            scales,
            channels,
            target_channels,
            output_pixel,
        );
    }
    let mut output = image_from_native_bytes(width, height, output, target_mode)?;
    preserve_target_padding(
        source,
        image.hidden_pixel_lanes(),
        3,
        width,
        height,
        &mut output,
        channels as u32,
    )?;
    Ok(output)
}

/// Applies the scalar LUT directly to a native four-byte source carrier.
///
/// The mode owner supplies the exact typed buffer and the operation preserves
/// the source's fourth sample when a three-channel table expands to four
/// output channels. This is alpha for RGBA and K for CMYK; the byte kernel
/// does not reinterpret or convert either source mode.
// VERIFY: source=reviewed@2027-01-01/color3dlut-rgba; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_native_rgba_samples(
    image: &RgbaImage,
    size: (u32, u32, u32),
    table: &[f64],
    channels: u32,
    target_mode: Mode,
) -> Result<DynamicImage, PilError> {
    let (width, height) = image.dimensions();
    let source_len = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| PilError::DimensionError("Color3DLut source size overflows".into()))?;
    let source = image
        .as_raw()
        .get(..source_len)
        .ok_or_else(|| PilError::InternalError("native Color3DLut source shape mismatch".into()))?;
    let target_channels = target_storage_channels(target_mode)?;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(width, height, target_channels as u8)?;
    let size = (size.0 as usize, size.1 as usize, size.2 as usize);
    let channels = channels as usize;
    let scales = color_scales(size);
    let prepared = prepare_table(table)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    for (source_pixel, output_pixel) in source
        .chunks_exact(4)
        .zip(output.chunks_exact_mut(target_channels))
    {
        write_pixel(
            [
                source_pixel[0],
                source_pixel[1],
                source_pixel[2],
                source_pixel[3],
            ],
            true,
            &prepared,
            size,
            scales,
            channels,
            target_channels,
            output_pixel,
        );
    }
    let mut output = image_from_native_bytes(width, height, output, target_mode)?;
    preserve_target_padding(source, None, 4, width, height, &mut output, channels as u32)?;
    Ok(output)
}

/// Retain the fourth physical byte copied by the three-channel LUT path when
/// the destination uses a compact three-channel carrier.
// VERIFY: source=reviewed@2027-01-01/color3dlut-padding; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn preserve_target_padding(
    source: &[u8],
    source_hidden_lanes: Option<&HiddenPixelLanes>,
    source_channels: usize,
    width: u32,
    height: u32,
    output: &mut DynamicImage,
    table_channels: u32,
) -> Result<(), PilError> {
    if output.mode().band_count() != 3 || table_channels != 3 {
        return Ok(());
    }
    let pixel_count = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::DimensionError("Color3DLut padding extent overflows".into()))?;
    let lanes = match source_channels {
        3 => match source_hidden_lanes {
            Some(lanes) if lanes.lane_count() == 1 && lanes.pixel_count() == pixel_count => {
                Some(lanes.try_clone()?)
            }
            Some(_) => {
                return Err(PilError::InternalError(
                    "Color3DLut source padding did not match its image".into(),
                ));
            }
            None => HiddenPixelLanes::constant(1, pixel_count, [u8::MAX, 0]),
        },
        4 => {
            let expected = pixel_count.checked_mul(4).ok_or_else(|| {
                PilError::DimensionError("Color3DLut source padding size overflows".into())
            })?;
            if source.len() != expected {
                return Err(PilError::InternalError(
                    "Color3DLut four-band source shape mismatch".into(),
                ));
            }
            let padding = try_alpha_padding(source, pixel_count)?;
            Some(
                HiddenPixelLanes::per_pixel(1, pixel_count, padding).ok_or_else(|| {
                    PilError::InternalError("Color3DLut RGB output padding shape mismatch".into())
                })?,
            )
        }
        _ => {
            return Err(PilError::InternalError(
                "Color3DLut source has an unsupported channel count".into(),
            ));
        }
    };
    if output.replace_hidden_pixel_lanes(lanes) {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "Color3DLut RGB output padding did not match its image".into(),
        ))
    }
}

// VERIFY: source=reviewed@2027-01-01/color3dlut-output; parity=pending; benchmark=pending
pub(super) fn image_from_native_bytes(
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    target_mode: Mode,
) -> Result<DynamicImage, PilError> {
    match target_mode {
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageLab8 | Mode::ImageHsv8 => {
            let image = RgbImage::from_raw(width, height, bytes)
                .ok_or_else(|| PilError::InternalError("color3dlut output size mismatch".into()))?;
            Ok(match target_mode {
                Mode::ImageRgb8 => DynamicImage::ImageRgb8(image),
                Mode::ImageYCbCr8 => DynamicImage::ImageYCbCr8(image),
                Mode::ImageLab8 => DynamicImage::ImageLab8(image),
                Mode::ImageHsv8 => DynamicImage::ImageHsv8(image),
                _ => unreachable!("validated three-channel Color3DLut target"),
            })
        }
        Mode::ImageRgba8 | Mode::ImageCmyk8 | Mode::ImageRgbPremultiplied8 | Mode::ImageRgbx8 => {
            let image = RgbaImage::from_raw(width, height, bytes)
                .ok_or_else(|| PilError::InternalError("color3dlut output size mismatch".into()))?;
            Ok(match target_mode {
                Mode::ImageRgba8 => DynamicImage::ImageRgba8(image),
                Mode::ImageCmyk8 => DynamicImage::ImageCmyk8(image),
                Mode::ImageRgbPremultiplied8 => DynamicImage::ImageRgbPremultiplied8(image),
                Mode::ImageRgbx8 => DynamicImage::ImageRgbx8(image),
                _ => unreachable!("validated four-channel Color3DLut target"),
            })
        }
        _ => Err(PilError::InternalError(
            "validated color3dlut target mode was not RGB, RGBA, or CMYK".into(),
        )),
    }
}

// VERIFY: source=reviewed@2027-01-01/color3dlut-storage; parity=pending; benchmark=pending
pub(super) fn target_storage_channels(mode: Mode) -> Result<usize, PilError> {
    match mode {
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageLab8 | Mode::ImageHsv8 => Ok(3),
        Mode::ImageRgba8 | Mode::ImageCmyk8 | Mode::ImageRgbPremultiplied8 | Mode::ImageRgbx8 => {
            Ok(4)
        }
        _ => Err(PilError::InternalError(
            "validated Color3DLut target has no native storage".into(),
        )),
    }
}
