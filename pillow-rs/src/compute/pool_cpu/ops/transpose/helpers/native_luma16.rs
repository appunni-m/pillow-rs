//! Typed native-sample movement for Pillow's I;16 mode identities.

use crate::error::PilError;
use crate::raster::{EncodableLayout, ImageBuffer, Pixel};
use wide::u16x8;

/// Vertically flips an exact typed u16 raster without changing sample bits.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn flip_image<P>(
    image: &ImageBuffer<P, Vec<u16>>,
) -> Result<Option<(ImageBuffer<P, Vec<u16>>, u64, u64)>, PilError>
where
    P: Pixel<Subpixel = u16>,
{
    let (width, height) = image.dimensions();
    let Some(row_len) = usize::try_from(width).ok() else {
        return Ok(None);
    };
    let Some(height_usize) = usize::try_from(height).ok() else {
        return Ok(None);
    };
    if row_len == 0 || height_usize == 0 {
        return Ok(None);
    }
    let Some(total_samples) = row_len.checked_mul(height_usize) else {
        return Ok(None);
    };
    let source = image.as_raw();
    if source.len() != total_samples {
        return Ok(None);
    }

    let mut output = ImageBuffer::try_new(width, height)?;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for output_row in 0..height_usize {
        let source_row = height_usize - 1 - output_row;
        let Some(source_start) = source_row.checked_mul(row_len) else {
            return Ok(None);
        };
        let Some(output_start) = output_row.checked_mul(row_len) else {
            return Ok(None);
        };
        let Some(source_row) = source.get(source_start..source_start + row_len) else {
            return Ok(None);
        };
        let Some(output_row) = output.get_mut(output_start..output_start + row_len) else {
            return Ok(None);
        };
        let Some((blocks, tail)) = copy_samples(source_row, output_row) else {
            return Ok(None);
        };
        vector_blocks = vector_blocks.saturating_add(blocks);
        scalar_tail = scalar_tail.saturating_add(tail);
    }
    Ok(Some((output, vector_blocks, scalar_tail)))
}

/// Mirrors exact u16 samples while retaining each sample's native byte order.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn mirror_image<P>(
    image: &ImageBuffer<P, Vec<u16>>,
) -> Result<Option<(ImageBuffer<P, Vec<u16>>, u64, u64)>, PilError>
where
    P: Pixel<Subpixel = u16>,
{
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let Some(sample_count) = usize::try_from(width)
        .ok()
        .and_then(|width| usize::try_from(height).ok()?.checked_mul(width))
    else {
        return Ok(None);
    };
    if image.as_raw().len() != sample_count {
        return Ok(None);
    }
    let source = image.as_raw().as_slice().as_bytes();
    let Some((bytes, vector_blocks, scalar_tail)) =
        super::native_mirror::mirror_bytes(source, width, height, 2)?
    else {
        return Ok(None);
    };
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(bytes.len() / 2)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for sample in bytes.chunks_exact(2) {
        samples.push(u16::from_ne_bytes([sample[0], sample[1]]));
    }
    let Some(output) = ImageBuffer::from_raw(width, height, samples) else {
        return Ok(None);
    };
    Ok(Some((output, vector_blocks, scalar_tail)))
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn copy_samples(source: &[u16], output: &mut [u16]) -> Option<(u64, u64)> {
    if source.len() != output.len() {
        return None;
    }
    let vector_samples = source.len() / 8 * 8;
    let mut vector_blocks = 0u64;
    for offset in (0..vector_samples).step_by(8) {
        let Some(samples) = source
            .get(offset..offset + 8)
            .and_then(|samples| <[u16; 8]>::try_from(samples).ok())
        else {
            return None;
        };
        output[offset..offset + 8].copy_from_slice(&u16x8::new(samples).to_array());
        vector_blocks = vector_blocks.saturating_add(1);
    }
    let tail_samples = source.len() - vector_samples;
    if tail_samples != 0 {
        let mut padded = [0u16; 8];
        let Some(tail) = source.get(vector_samples..) else {
            return None;
        };
        padded[..tail_samples].copy_from_slice(tail);
        let block = u16x8::new(padded).to_array();
        output[vector_samples..].copy_from_slice(&block[..tail_samples]);
        vector_blocks = vector_blocks.saturating_add(1);
    }
    Some((vector_blocks, (tail_samples * 2) as u64))
}
