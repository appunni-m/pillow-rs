//! Exact sample-copy nearest resampling for native typed buffers.

use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

pub(crate) type BoxBounds = Option<(f64, f64, f64, f64)>;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn resize<P: Pixel>(
    input: &ImageBuffer<P, Vec<P::Subpixel>>,
    destination_width: u32,
    destination_height: u32,
    bounds: BoxBounds,
) -> Result<ImageBuffer<P, Vec<P::Subpixel>>, PilError> {
    let mut output = ImageBuffer::try_new(destination_width, destination_height)?;
    let (source_width, source_height) = input.dimensions();
    if source_width == 0 || source_height == 0 || destination_width == 0 || destination_height == 0
    {
        return Ok(output);
    }
    let channels = usize::from(P::CHANNEL_COUNT);
    let source_samples: &[P::Subpixel] = input.as_raw();
    let output_samples: &mut [P::Subpixel] = &mut output;

    let (left, top, scale_x, scale_y) = match bounds {
        Some((left, top, right, bottom)) => {
            let left = left as f32;
            let top = top as f32;
            let right = right as f32;
            let bottom = bottom as f32;
            (
                f64::from(left),
                f64::from(top),
                f64::from(right - left) / f64::from(destination_width),
                f64::from(bottom - top) / f64::from(destination_height),
            )
        }
        None => (
            0.0,
            0.0,
            f64::from(source_width) / f64::from(destination_width),
            f64::from(source_height) / f64::from(destination_height),
        ),
    };

    let mut x_table = Vec::new();
    x_table
        .try_reserve_exact(destination_width as usize)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    let mut source_x = left + scale_x * 0.5;
    for _ in 0..destination_width {
        let coordinate = source_x as u32;
        x_table.push(if coordinate >= source_width {
            source_width - 1
        } else {
            coordinate
        });
        source_x += scale_x;
    }

    let mut source_y = top + scale_y * 0.5;
    for destination_y in 0..destination_height {
        let coordinate = if source_y >= f64::from(source_height) {
            source_height - 1
        } else {
            source_y as u32
        };
        for (destination_x, &source_x) in x_table.iter().enumerate() {
            let source_start =
                ((coordinate as usize * source_width as usize) + source_x as usize) * channels;
            let destination_start =
                ((destination_y as usize * destination_width as usize) + destination_x) * channels;
            output_samples[destination_start..destination_start + channels]
                .copy_from_slice(&source_samples[source_start..source_start + channels]);
        }
        source_y += scale_y;
    }
    Ok(output)
}

/// Copies a multi-byte typed image, which has no omitted physical byte lanes.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn copy_buffer<P: Pixel>(
    input: &ImageBuffer<P, Vec<P::Subpixel>>,
) -> Result<ImageBuffer<P, Vec<P::Subpixel>>, PilError> {
    let sample_count = (input.width() as usize)
        .checked_mul(input.height() as usize)
        .and_then(|pixels| pixels.checked_mul(usize::from(P::CHANNEL_COUNT)))
        .ok_or_else(|| PilError::DimensionError("typed Resize sample count overflow".into()))?;
    let source = input.as_raw().get(..sample_count).ok_or_else(|| {
        PilError::InternalError("typed Resize source buffer shape mismatch".into())
    })?;
    let samples = try_copy_samples(source)?;
    ImageBuffer::from_raw(input.width(), input.height(), samples).ok_or_else(|| {
        PilError::ValueError("typed Resize copy shape must match its dimensions".into())
    })
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn try_copy_samples<T: Copy>(samples: &[T]) -> Result<Vec<T>, PilError> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(samples.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    copy.extend_from_slice(samples);
    Ok(copy)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn try_zeroed_samples<T: Copy + Default>(length: usize) -> Result<Vec<T>, PilError> {
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(length)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    samples.resize(length, T::default());
    Ok(samples)
}
