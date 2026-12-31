//! Default native ImageLab8 Sharpness implementation.

// NO_PILLOW_SUPPORT: native Sharpness execution extends Pillow for this mode.
use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::error::PilError;
use crate::raster::{ImageBuffer, RgbImage};

const BUFFER_ERROR: &str = "enhance_sharpness: buffer error";

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbImage, factor: f64) -> Result<RgbImage, PilError> {
    if factor == 1.0 {
        return source.try_clone_owned();
    }
    let (length, row_stride) = checked_shape(source.width(), source.height())?;
    let input = source.as_raw();
    if input.len() != length {
        return Err(PilError::ValueError(BUFFER_ERROR.into()));
    }
    let width = source.width() as usize;
    let height = source.height() as usize;
    let layout = SharpnessLayout {
        width,
        height,
        row_stride,
    };
    let alpha = factor as f32;
    let mut output = try_copy_bytes(input)?;
    for y in 0..height {
        for x in 0..width {
            let pixel = y * row_stride + x * 3;
            for channel in 0..3 {
                let sample = pixel + channel;
                let center = public_sample(input[sample], channel);
                let smooth = smooth_sample(input, sample, channel, x, y, layout);
                let filtered = alpha
                    .mul_add(f32::from(center) - f32::from(smooth), f32::from(smooth))
                    .clamp(0.0, 255.0) as u8;
                output[sample] = stored_sample(filtered, channel);
            }
        }
    }
    ImageBuffer::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::ValueError(BUFFER_ERROR.into()))
}

#[derive(Clone, Copy)]
struct SharpnessLayout {
    width: usize,
    height: usize,
    row_stride: usize,
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
fn checked_shape(width: u32, height: u32) -> Result<(usize, usize), PilError> {
    let width = width as usize;
    let height = height as usize;
    let row_stride = width
        .checked_mul(3)
        .ok_or_else(|| PilError::ValueError(BUFFER_ERROR.into()))?;
    let length = row_stride
        .checked_mul(height)
        .ok_or_else(|| PilError::ValueError(BUFFER_ERROR.into()))?;
    Ok((length, row_stride))
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
#[inline]
fn public_sample(sample: u8, channel: usize) -> u8 {
    // LAB A/B bytes are centered in the Rust carrier; the Pillow channels are unsigned.
    if channel == 0 {
        sample
    } else {
        sample.wrapping_add(128)
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
#[inline]
fn stored_sample(sample: u8, channel: usize) -> u8 {
    if channel == 0 {
        sample
    } else {
        sample.wrapping_sub(128)
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
fn smooth_sample(
    input: &[u8],
    sample: usize,
    channel: usize,
    x: usize,
    y: usize,
    layout: SharpnessLayout,
) -> u8 {
    if x == 0 || x + 1 >= layout.width || y == 0 || y + 1 >= layout.height {
        return public_sample(input[sample], channel);
    }
    let above = sample - layout.row_stride;
    let below = sample + layout.row_stride;
    let left = 3;
    let center = public_sample(input[sample], channel);
    let sum = u16::from(public_sample(input[below - left], channel))
        + u16::from(public_sample(input[below], channel))
        + u16::from(public_sample(input[below + left], channel))
        + u16::from(public_sample(input[sample - left], channel))
        + u16::from(center) * 5
        + u16::from(public_sample(input[sample + left], channel))
        + u16::from(public_sample(input[above - left], channel))
        + u16::from(public_sample(input[above], channel))
        + u16::from(public_sample(input[above + left], channel));
    ((sum + 6) / 13) as u8
}
