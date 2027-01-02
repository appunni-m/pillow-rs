//! Native byte-channel implementation for the direct Pillow ModeFilter.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute<P, const CHANNELS: usize>(
    image: &ImageBuffer<P, Vec<u8>>,
    size: u32,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    let dimensions = CheckedDims::new_allow_empty(image.width(), image.height(), CHANNELS as u8)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "ModeFilter source bytes do not match its typed channel layout".into(),
        ));
    }
    let output = mode_filter_native_bytes::<CHANNELS>(
        image.as_raw(),
        dimensions.width as usize,
        dimensions.height as usize,
        size,
    )?;
    ImageBuffer::from_raw(dimensions.width, dimensions.height, output)
        .ok_or_else(|| PilError::InternalError("ModeFilter output shape mismatch".into()))
}

// VERIFY: source=reviewed@2027-01-02/mode-filter-histogram; allocation=fallible; parity=pass@mode-filter-matrix-20270102-arm64; benchmark=pass@mode-filter-standard-20270102-arm64
pub(super) fn mode_filter_native_bytes<const CHANNELS: usize>(
    raw: &[u8],
    width: usize,
    height: usize,
    size: u32,
) -> Result<Vec<u8>, PilError> {
    let width = u32::try_from(width)
        .map_err(|_| PilError::DimensionError("ModeFilter width exceeds u32".into()))?;
    let height = u32::try_from(height)
        .map_err(|_| PilError::DimensionError("ModeFilter height exceeds u32".into()))?;
    let dimensions = CheckedDims::new_allow_empty(width, height, CHANNELS as u8)?;
    let mut output = dimensions.try_alloc_buffer()?;
    let width = width as i32;
    let height = height as i32;
    let half = (size / 2) as i32;
    if half == 0 {
        output.copy_from_slice(raw);
        return Ok(output);
    }
    let mut histograms = [[0u32; 256]; CHANNELS];

    for y in 0..height {
        for x in 0..width {
            let modes = accumulate_neighborhood::<CHANNELS>(
                raw,
                &mut histograms,
                (width, height),
                (x, y),
                half,
            );
            write_mode_pixel::<CHANNELS>(raw, &mut output, modes, width, (x, y));
        }
    }
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-02/mode-filter-histogram; parity=pass@mode-filter-matrix-20270102-arm64; benchmark=pass@mode-filter-standard-20270102-arm64
fn accumulate_neighborhood<const CHANNELS: usize>(
    raw: &[u8],
    histograms: &mut [[u32; 256]; CHANNELS],
    shape: (i32, i32),
    center: (i32, i32),
    half: i32,
) -> [(u8, u32); CHANNELS] {
    let (width, height) = shape;
    let (x, y) = center;
    let mut touched = [[0u8; 256]; CHANNELS];
    let mut lengths = [0usize; CHANNELS];
    let mut modes = [(0u8, 0u32); CHANNELS];
    for source_y in (y - half).max(0)..=(y + half).min(height - 1) {
        for source_x in (x - half).max(0)..=(x + half).min(width - 1) {
            let base = ((source_y * width + source_x) as usize) * CHANNELS;
            for (channel, histogram) in histograms.iter_mut().enumerate() {
                let value = raw[base + channel];
                let count = &mut histogram[usize::from(value)];
                if *count == 0 {
                    touched[channel][lengths[channel]] = value;
                    lengths[channel] += 1;
                }
                *count += 1;
                let (best, maximum) = &mut modes[channel];
                if *count > *maximum || (*count == *maximum && value < *best) {
                    *best = value;
                    *maximum = *count;
                }
            }
        }
    }
    for (channel, histogram) in histograms.iter_mut().enumerate() {
        for &value in &touched[channel][..lengths[channel]] {
            histogram[usize::from(value)] = 0;
        }
    }
    modes
}

// VERIFY: source=reviewed@2027-01-02/mode-filter-histogram; parity=pass@mode-filter-matrix-20270102-arm64; benchmark=pass@mode-filter-standard-20270102-arm64
fn write_mode_pixel<const CHANNELS: usize>(
    raw: &[u8],
    output: &mut [u8],
    modes: [(u8, u32); CHANNELS],
    width: i32,
    center: (i32, i32),
) {
    let (x, y) = center;
    let pixel = ((y * width + x) as usize) * CHANNELS;
    for (channel, (mode, max_count)) in modes.into_iter().enumerate() {
        output[pixel + channel] = if max_count > 2 {
            mode
        } else {
            raw[pixel + channel]
        };
    }
}
