//! Native RGB8 quantization strategy for the CPU Default architecture.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::helpers::quantization::{
    kmeans_refine, map_pixels_to_fixed_palette, maxcoverage_quantize_rgb, median_cut_quantize_rgb,
    quantize_octree_rgb,
};
use crate::error::PilError;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
/// Quantizes the native RGB buffer without creating an intermediate raster.
pub(crate) fn execute(
    image: &RgbImage,
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    execute_rgb_samples(image.as_raw(), width, height, colors, kmeans, method)
}

// TODO(pillow-rs#3ptb): freeze overlong direct Rust RGB carrier outputs across
// each reducer method as target-only cases.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Quantizes RGB samples already produced by the source mode's operation path.
pub(crate) fn execute_rgb_samples(
    pixels: &[u8],
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let dimensions = CheckedDims::new_allow_empty(width, height, 3)?;
    let Some(pixels) = pixels.get(..dimensions.total_bytes()) else {
        return Err(PilError::InternalError(
            "RGB quantization source is shorter than its logical image extent".to_owned(),
        ));
    };
    match method {
        2 => quantize_octree(pixels, width, height, colors),
        1 => quantize_maxcoverage(pixels, colors, kmeans),
        0 => quantize_median_cut(pixels, colors, kmeans),
        3 => Err(PilError::ValueError(
            "dependency required by this method was not enabled at compile time".into(),
        )),
        _ => Err(PilError::ValueError("quantization error".into())),
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Maps native RGB samples to a caller-supplied RGB palette.
pub(crate) fn execute_with_palette(
    image: &RgbImage,
    palette: &[[u8; 3]],
    dither: bool,
) -> Result<Vec<u8>, PilError> {
    map_pixels_to_fixed_palette(
        image.as_raw(),
        image.width(),
        image.height(),
        palette,
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
fn quantize_octree(
    pixels: &[u8],
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let (indices, rgba_palette) = quantize_octree_rgb(pixels, width, height, colors)?;
    Ok((indices, rgb_palette(&rgba_palette)?, None))
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
fn quantize_maxcoverage(
    pixels: &[u8],
    colors: usize,
    kmeans: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let (indices, palette) = maxcoverage_quantize_rgb(pixels, colors, kmeans)?;
    Ok((indices, flatten_palette(&palette)?, None))
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
fn quantize_median_cut(
    pixels: &[u8],
    colors: usize,
    kmeans: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let mut pixel_list = if kmeans > 0 {
        try_buffer_with_capacity(pixels.len() / 3)?
    } else {
        Vec::new()
    };
    if kmeans > 0 {
        for pixel in pixels.chunks_exact(3) {
            pixel_list.push([pixel[0], pixel[1], pixel[2]]);
        }
    }
    let (indices, mut palette) = median_cut_quantize_rgb(pixels, colors)?;
    let indices = refine_kmeans(indices, &pixel_list, &mut palette, kmeans)?;
    Ok((indices, flatten_palette(&palette)?, None))
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
fn refine_kmeans(
    indices: Vec<u8>,
    pixels: &[[u8; 3]],
    palette: &mut [[u8; 3]],
    kmeans: u32,
) -> Result<Vec<u8>, PilError> {
    if kmeans == 0 {
        return Ok(indices);
    }
    let mut wide_indices = try_buffer_with_capacity(indices.len())?;
    wide_indices.extend(indices.into_iter().map(u32::from));
    kmeans_refine(pixels, palette, &mut wide_indices, kmeans - 1)?;
    let mut output = try_buffer_with_capacity(wide_indices.len())?;
    output.extend(wide_indices.into_iter().map(|index| index as u8));
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn flatten_palette(palette: &[[u8; 3]]) -> Result<Vec<u8>, PilError> {
    let byte_count = palette
        .len()
        .checked_mul(3)
        .ok_or_else(|| PilError::InternalError("quantize palette size overflow".into()))?;
    let mut output = try_buffer_with_capacity(byte_count)?;
    for color in palette {
        output.extend_from_slice(color);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rgb_palette(palette: &[u8]) -> Result<Vec<u8>, PilError> {
    let color_count = palette.len() / 4;
    let output_len = color_count
        .checked_mul(3)
        .ok_or_else(|| PilError::InternalError("quantize palette size overflow".into()))?;
    let mut output = try_buffer_with_capacity(output_len)?;
    for color in palette.chunks_exact(4) {
        output.extend_from_slice(&color[..3]);
    }
    Ok(output)
}
