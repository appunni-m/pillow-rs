//! Palette lookups shared by the native P and PA Convert strategies.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, GrayImage, Mode};

use super::super::super::ops::{ConvertWrapperMetadata, PreparedConvertOutput};

pub(crate) use crate::compute::pool_cpu::helpers::palette::{alpha, color};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn web_palette_from_pixels(
    width: u32,
    height: u32,
    pixels: impl Iterator<Item = [u8; 3]>,
    dither: bool,
    target: Mode,
    metadata: ConvertWrapperMetadata,
) -> Result<PreparedConvertOutput, PilError> {
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    let rgb_length = pixel_count
        .checked_mul(3)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    let mut rgb_samples = Vec::new();
    rgb_samples
        .try_reserve_exact(rgb_length)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for pixel in pixels.take(pixel_count) {
        rgb_samples.extend_from_slice(&pixel);
    }
    if rgb_samples.len() != rgb_length {
        return Err(PilError::ValueError("palette conversion failed".into()));
    }
    web_palette_from_rgb_samples(
        width,
        height,
        &rgb_samples,
        dither,
        target,
        |_| u8::MAX,
        metadata,
    )
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn web_palette_from_rgb_samples(
    width: u32,
    height: u32,
    rgb_samples: &[u8],
    dither: bool,
    target: Mode,
    alpha: impl FnMut(usize) -> u8,
    metadata: ConvertWrapperMetadata,
) -> Result<PreparedConvertOutput, PilError> {
    let (indices, palette) = crate::compute::pool_cpu::helpers::quantization::web_palette_quantize(
        rgb_samples,
        width,
        height,
        dither,
    )?;
    match target {
        Mode::ImagePalette8 => {
            palette_index_output(width, height, indices, palette, None, metadata)
        }
        Mode::ImagePaletteAlpha8 => {
            palette_alpha_output(width, height, indices, palette, alpha, metadata)
        }
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn palette_index_output(
    width: u32,
    height: u32,
    indices: Vec<u8>,
    palette: Vec<u8>,
    palette_alpha: Option<Vec<u8>>,
    metadata: ConvertWrapperMetadata,
) -> Result<PreparedConvertOutput, PilError> {
    let image = GrayImage::from_raw(width, height, indices)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    Ok(PreparedConvertOutput {
        image: DynamicImage::ImagePalette8(image),
        palette: Some(palette),
        palette_alpha,
        wrapper_metadata: Some(metadata),
    })
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn palette_alpha_output(
    width: u32,
    height: u32,
    indices: Vec<u8>,
    palette: Vec<u8>,
    mut alpha: impl FnMut(usize) -> u8,
    metadata: ConvertWrapperMetadata,
) -> Result<PreparedConvertOutput, PilError> {
    let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, 2)?;
    if indices.len() != dimensions.total_pixels() {
        return Err(PilError::ValueError("palette conversion failed".into()));
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(dimensions.total_bytes())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for (position, index) in indices.into_iter().enumerate() {
        samples.extend_from_slice(&[index, alpha(position)]);
    }
    let image = GrayAlphaImage::from_raw(width, height, samples)
        .ok_or_else(|| PilError::ValueError("palette conversion failed".into()))?;
    Ok(PreparedConvertOutput {
        image: DynamicImage::ImagePaletteAlpha8(image),
        palette: Some(palette),
        palette_alpha: None,
        wrapper_metadata: Some(metadata),
    })
}
