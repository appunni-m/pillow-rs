//! Pillow palette-plane extraction from the native RGBA octree result.

use super::RgbaPixelSource;
use super::octree::{quantize_octree_rgba, quantize_octree_rgba_source};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;

// TODO(pillow-rs#3ptb): freeze overlong direct Rust RGBA carrier outputs as
// target-only cases, including the palette and alpha planes.
// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Applies the RGBA FASTOCTREE policy and separates Pillow's palette channels.
pub(crate) fn quantize_rgba_samples(
    samples: &[u8],
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), PilError> {
    let dimensions = CheckedDims::new_allow_empty(width, height, 4)?;
    let Some(samples) = samples.get(..dimensions.total_bytes()) else {
        return Err(PilError::InternalError(
            "RGBA quantization source is shorter than its logical image extent".to_owned(),
        ));
    };
    let (indices, palette) = quantize_octree_rgba(samples, width, height, colors, true)?;
    split_rgba_palette(indices, palette)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Applies FASTOCTREE to a mode-defined RGBA source without an RGBA image.
pub(crate) fn quantize_rgba_source<S>(
    source: &S,
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), PilError>
where
    S: RgbaPixelSource + ?Sized,
{
    let (indices, palette) = quantize_octree_rgba_source(source, width, height, colors)?;
    split_rgba_palette(indices, palette)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn split_rgba_palette(
    indices: Vec<u8>,
    palette: Vec<u8>,
) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), PilError> {
    let color_count = palette.len() / 4;
    let rgb_capacity = color_count
        .checked_mul(3)
        .ok_or_else(|| PilError::InternalError("RGBA palette size overflow".into()))?;
    let mut rgb = try_buffer_with_capacity(rgb_capacity)?;
    let mut alpha = try_buffer_with_capacity(color_count)?;
    for color in palette.chunks_exact(4) {
        rgb.extend_from_slice(&color[..3]);
        alpha.push(color[3]);
    }
    Ok((indices, rgb, alpha))
}
