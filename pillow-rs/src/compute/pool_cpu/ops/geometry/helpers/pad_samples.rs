//! Exact native-sample canvas allocation and row copying.

#![allow(
    unsafe_code,
    reason = "validated Pad kernels initialize a fallible spare-capacity buffer with native samples"
)]

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::{self, PadFrame};
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};
use std::mem::MaybeUninit;

// TODO(pillow-rs#3ptb): keep AVX-512F Pad candidates only if native full-call
// parity holds and latency improves without regressing small outputs.

/// Repeats one pixel pattern with a fallible allocation.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn repeat_fill<T: Copy>(pattern: &[T], count: usize) -> Result<Vec<T>, PilError> {
    if pattern.is_empty() {
        return Err(PilError::InternalError(
            "Pad fill pattern must contain a pixel".into(),
        ));
    }
    let total = pattern
        .len()
        .checked_mul(count)
        .ok_or_else(|| PilError::DimensionError("Pad fill extent overflow".into()))?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(total)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    if total == 0 {
        return Ok(output);
    }
    output.extend_from_slice(pattern);
    while output.len() < total {
        let copy_len = output.len().min(total - output.len());
        output.extend_from_within(..copy_len);
    }
    Ok(output)
}

/// Pads one already-resized native buffer without changing its pixel type.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn pad<P, T>(
    source: &ImageBuffer<P, Vec<T>>,
    frame: PadFrame,
    fill: [T; 4],
) -> Result<ImageBuffer<P, Vec<T>>, PilError>
where
    P: Pixel<Subpixel = T>,
    T: Copy,
{
    // SAFETY: the fill callback rejects invalid shapes before writing and then initializes every
    // slot with a copied, valid T sample before returning success.
    unsafe {
        pad_with_kernels(
            source,
            frame,
            fill,
            |samples, pixel| {
                if pixel.is_empty() {
                    return Err(PilError::InternalError(
                        "Pad fill pattern must contain a pixel".into(),
                    ));
                }
                if samples.len() % pixel.len() != 0 {
                    return Err(PilError::InternalError(
                        "Pad fill sample shape mismatch".into(),
                    ));
                }
                for output_pixel in samples.chunks_exact_mut(pixel.len()) {
                    for (sample, value) in output_pixel.iter_mut().zip(pixel.iter().copied()) {
                        sample.write(value);
                    }
                }
                Ok((0, 0))
            },
            |destination, source| {
                destination.copy_from_slice(source);
                Ok((0, 0))
            },
        )
    }
    .map(|(image, _, _)| image)
}

/// Pads native samples while injecting statically dispatched fill and row-copy kernels.
///
/// # Safety
/// The fill callback must initialize every element with a valid `T` before returning `Ok`.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) unsafe fn pad_with_kernels<P, T, F, C>(
    source: &ImageBuffer<P, Vec<T>>,
    frame: PadFrame,
    fill: [T; 4],
    mut fill_output: F,
    mut copy_row: C,
) -> Result<(ImageBuffer<P, Vec<T>>, u64, u64), PilError>
where
    P: Pixel<Subpixel = T>,
    T: Copy,
    F: FnMut(&mut [MaybeUninit<T>], &[T]) -> Result<(u64, u64), PilError>,
    C: FnMut(&mut [T], &[T]) -> Result<(u64, u64), PilError>,
{
    let channels = usize::from(P::CHANNEL_COUNT);
    let pixel_bytes = channels
        .checked_mul(std::mem::size_of::<T>())
        .and_then(|bytes| u8::try_from(bytes).ok())
        .ok_or_else(|| PilError::DimensionError("Pad pixel size overflow".into()))?;
    let dims = CheckedDims::new_allow_empty(frame.width, frame.height, pixel_bytes)?;
    let sample_bytes = std::mem::size_of::<T>();
    if sample_bytes == 0 {
        return Err(PilError::InternalError(
            "Pad cannot allocate zero-sized samples".into(),
        ));
    }
    let sample_count = dims.total_bytes() / sample_bytes;
    let width = usize::try_from(frame.width)
        .map_err(|_| PilError::DimensionError("Pad output width overflow".into()))?;
    let height = usize::try_from(frame.height)
        .map_err(|_| PilError::DimensionError("Pad output height overflow".into()))?;
    let row_samples = width
        .checked_mul(channels)
        .ok_or_else(|| PilError::DimensionError("Pad output row overflow".into()))?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(sample_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    let (mut vector_blocks, mut scalar_tail) = fill_output(
        &mut output.spare_capacity_mut()[..sample_count],
        &fill[..channels],
    )?;
    // SAFETY: successful fill kernels initialize every element of this exact spare-capacity
    // prefix with valid `T` values. Default writes each sample; AVX-512F uses only primitive
    // carriers for which every bit pattern is valid. Errors return before changing the length.
    unsafe { output.set_len(sample_count) };

    let source_width = usize::try_from(source.width())
        .map_err(|_| PilError::DimensionError("Pad source width overflow".into()))?;
    let source_height = usize::try_from(source.height())
        .map_err(|_| PilError::DimensionError("Pad source height overflow".into()))?;
    let source_stride = source_width
        .checked_mul(channels)
        .ok_or_else(|| PilError::DimensionError("Pad source row overflow".into()))?;
    let source_count = source_stride
        .checked_mul(source_height)
        .ok_or_else(|| PilError::DimensionError("Pad source buffer overflow".into()))?;
    if source_count != source.as_raw().len() {
        return Err(PilError::InternalError(
            "Pad source buffer shape mismatch".into(),
        ));
    }

    let x_window = pad_dimensions::clipped_axis(frame.offset_x, source_width, width);
    let y_window = pad_dimensions::clipped_axis(frame.offset_y, source_height, height);
    let copy_width = x_window.length;
    let copy_height = y_window.length;
    let copy_samples = copy_width
        .checked_mul(channels)
        .ok_or_else(|| PilError::DimensionError("Pad content row overflow".into()))?;
    for y in 0..copy_height {
        let source_start =
            (y_window.source_start + y) * source_stride + x_window.source_start * channels;
        let target_start =
            (y_window.destination_start + y) * row_samples + x_window.destination_start * channels;
        let (blocks, tail) = copy_row(
            &mut output[target_start..target_start + copy_samples],
            &source.as_raw()[source_start..source_start + copy_samples],
        )?;
        vector_blocks += blocks;
        scalar_tail += tail;
    }

    ImageBuffer::from_raw(frame.width, frame.height, output)
        .map(|image| (image, vector_blocks, scalar_tail))
        .ok_or_else(|| PilError::InternalError("Pad output buffer shape mismatch".into()))
}

/// Builds a vertical Pad by appending complete fill rows around native samples.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn pad_vertical_append<P, T>(
    source: &ImageBuffer<P, Vec<T>>,
    frame: PadFrame,
    fill: [T; 4],
) -> Result<Option<ImageBuffer<P, Vec<T>>>, PilError>
where
    P: Pixel<Subpixel = T>,
    T: Copy,
{
    let Some(rows) = pad_dimensions::full_width_vertical_rows(source.dimensions(), frame) else {
        return Ok(None);
    };
    let channels = usize::from(P::CHANNEL_COUNT);
    let pixel_bytes = channels
        .checked_mul(std::mem::size_of::<T>())
        .and_then(|bytes| u8::try_from(bytes).ok())
        .ok_or_else(|| PilError::DimensionError("Pad pixel size overflow".into()))?;
    let dims = CheckedDims::new_allow_empty(frame.width, frame.height, pixel_bytes)?;
    let sample_count = dims.total_bytes() / std::mem::size_of::<T>();
    let width = usize::try_from(frame.width)
        .map_err(|_| PilError::DimensionError("Pad output width overflow".into()))?;
    let source_width = usize::try_from(source.width())
        .map_err(|_| PilError::DimensionError("Pad source width overflow".into()))?;
    let source_height = usize::try_from(source.height())
        .map_err(|_| PilError::DimensionError("Pad source height overflow".into()))?;
    let row_samples = width
        .checked_mul(channels)
        .ok_or_else(|| PilError::DimensionError("Pad output row overflow".into()))?;
    let source_samples = source_width
        .checked_mul(channels)
        .and_then(|stride| stride.checked_mul(source_height))
        .ok_or_else(|| PilError::DimensionError("Pad source buffer overflow".into()))?;
    if source_samples != source.as_raw().len() {
        return Err(PilError::InternalError(
            "Pad source buffer shape mismatch".into(),
        ));
    }
    let fill_row = repeat_fill(&fill[..channels], width)?;
    if fill_row.len() != row_samples {
        return Err(PilError::InternalError(
            "Pad fill row shape mismatch".into(),
        ));
    }

    let mut output = Vec::new();
    output
        .try_reserve_exact(sample_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for _ in 0..rows.top {
        output.extend_from_slice(&fill_row);
    }
    output.extend_from_slice(source.as_raw());
    for _ in 0..rows.bottom {
        output.extend_from_slice(&fill_row);
    }
    if output.len() != sample_count {
        return Err(PilError::InternalError(
            "Pad output buffer shape mismatch".into(),
        ));
    }
    ImageBuffer::from_raw(frame.width, frame.height, output)
        .map(Some)
        .ok_or_else(|| PilError::InternalError("Pad output buffer shape mismatch".into()))
}
