//! Sparse RGB PutPixel overrides applied during Thumbnail's 2x2 reduction.

use crate::raster::GenericImageView;

use std::collections::HashMap;

use crate::error::PilError;
use crate::pipeline::{PipelineOp, ResampleFilter};
use crate::raster::{DynamicImage, RgbImage};

pub(crate) struct ReducedRgbThumbnail {
    pub(crate) image: RgbImage,
    pub(crate) source_dimensions: (u32, u32),
    pub(crate) output_dimensions: (u32, u32),
    pub(crate) filter: ResampleFilter,
    pub(crate) sparse_nonzero_rows: Option<Vec<bool>>,
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn prepare(
    image: &DynamicImage,
    putpixel_ops: &[PipelineOp],
    thumbnail: &PipelineOp,
) -> Result<ReducedRgbThumbnail, PilError> {
    let DynamicImage::ImageRgb8(source) = image else {
        return Err(PilError::InternalError(
            "RGB thumbnail fusion source changed after admission".into(),
        ));
    };
    let PipelineOp::Thumbnail { w, h, filter, .. } = thumbnail else {
        return Err(PilError::InternalError(
            "RGB thumbnail fusion operation changed after admission".into(),
        ));
    };
    let (source_width, source_height) = image.dimensions();
    let reduced_width = source_width / 2;
    let reduced_height = source_height / 2;
    let overrides = collect_rgb_pixel_overrides(putpixel_ops, source_width, source_height)?;
    let Some((mut reduced_bytes, mut sparse_nonzero_rows)) =
        crate::compute::pool_cpu::ops::reduce::helpers::native_bytes::reduce_rgb_with_sparse_rows(
            source.as_raw(),
            source_width,
            source_height,
            2,
            2,
        )?
    else {
        return Err(PilError::InternalError(
            "RGB thumbnail reduction rejected its native source".into(),
        ));
    };

    apply_rgb_pixel_overrides(
        source.as_raw(),
        source_width,
        reduced_width,
        &overrides,
        &mut reduced_bytes,
        sparse_nonzero_rows.as_deref_mut(),
    )?;
    let reduced = RgbImage::from_raw(reduced_width, reduced_height, reduced_bytes)
        .ok_or_else(|| PilError::InternalError("RGB reduction buffer shape mismatch".into()))?;
    let mut reduced = DynamicImage::ImageRgb8(reduced);
    crate::compute::pool_cpu::ops::reduce::helpers::hidden_lanes::finish(
        image,
        &mut reduced,
        (2, 2),
    )?;
    let DynamicImage::ImageRgb8(reduced) = reduced else {
        return Err(PilError::InternalError(
            "RGB thumbnail reduction changed its mode".into(),
        ));
    };
    Ok(ReducedRgbThumbnail {
        image: reduced,
        source_dimensions: (source_width, source_height),
        output_dimensions: (
            (*w).max(1).min(source_width),
            (*h).max(1).min(source_height),
        ),
        filter: *filter,
        sparse_nonzero_rows,
    })
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn collect_rgb_pixel_overrides(
    putpixel_ops: &[PipelineOp],
    source_width: u32,
    source_height: u32,
) -> Result<HashMap<usize, [u8; 3]>, PilError> {
    let mut overrides = HashMap::new();
    for op in putpixel_ops {
        let PipelineOp::PutPixel {
            x,
            y,
            color,
            palette_index: false,
        } = op
        else {
            return Err(PilError::InternalError(
                "RGB PutPixel fusion received a different operation".into(),
            ));
        };
        if *x >= source_width || *y >= source_height {
            return Err(PilError::IndexError("image index out of range".into()));
        }
        let pixel_index = *y as usize * source_width as usize + *x as usize;
        let color = [color.0, color.1, color.2];
        if let Some(previous) = overrides.get_mut(&pixel_index) {
            *previous = color;
        } else {
            overrides
                .try_reserve(1)
                .map_err(|error| PilError::MemoryError(error.to_string()))?;
            overrides.insert(pixel_index, color);
        }
    }
    Ok(overrides)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
#[inline(always)]
fn apply_rgb_pixel_overrides(
    source_bytes: &[u8],
    source_width: u32,
    reduced_width: u32,
    overrides: &HashMap<usize, [u8; 3]>,
    reduced_bytes: &mut [u8],
    mut sparse_nonzero_rows: Option<&mut [bool]>,
) -> Result<(), PilError> {
    let mut affected_blocks =
        crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity::<usize>(
            overrides.len(),
        )?;
    for &pixel_index in overrides.keys() {
        let x = pixel_index % source_width as usize;
        let y = pixel_index / source_width as usize;
        affected_blocks.push((y / 2) * reduced_width as usize + x / 2);
    }
    // Preserve the previous BTreeSet's ascending block traversal.
    affected_blocks.sort_unstable();
    affected_blocks.dedup();
    for block_index in affected_blocks {
        let block_x = block_index % reduced_width as usize;
        let block_y = block_index / reduced_width as usize;
        let mut sums = [0u32; 3];
        for dy in 0..2usize {
            for dx in 0..2usize {
                let source_pixel_index =
                    (block_y * 2 + dy) * source_width as usize + block_x * 2 + dx;
                let sample = overrides
                    .get(&source_pixel_index)
                    .copied()
                    .unwrap_or_else(|| {
                        let offset = source_pixel_index * 3;
                        [
                            source_bytes[offset],
                            source_bytes[offset + 1],
                            source_bytes[offset + 2],
                        ]
                    });
                for channel in 0..3 {
                    sums[channel] += u32::from(sample[channel]);
                }
            }
        }

        let output_start = block_index * 3;
        for channel in 0..3 {
            reduced_bytes[output_start + channel] = ((sums[channel] + 2) >> 2) as u8;
        }
        if reduced_bytes[output_start..output_start + 3]
            .iter()
            .any(|&sample| sample != 0)
        {
            if let Some(nonzero_rows) = sparse_nonzero_rows.as_deref_mut() {
                nonzero_rows[block_index / reduced_width as usize] = true;
            }
        }
    }
    Ok(())
}
