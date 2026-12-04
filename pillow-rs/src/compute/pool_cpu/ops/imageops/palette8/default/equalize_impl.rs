//! Palette-index conversion used by Pillow's Equalize RGB path.
//!
//! Pillow explicitly converts P images to RGB before histogramming and
//! returns that RGB result. Keep this mode transition because it is part of
//! the operation contract, not to share an unrelated mode implementation.

use crate::compute::registry::support::PaletteInput;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Rgb, RgbImage};

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
// Equalize returns RGB for P input and drops palette transparency; map indices
// directly to that result instead of allocating an RGBA intermediate.
pub(crate) fn expand_to_rgb(indices: &GrayImage, palette: PaletteInput<'_>) -> RgbImage {
    match palette.rgb {
        Some(colors) => RgbImage::from_fn(indices.width(), indices.height(), |x, y| {
            let base = usize::from(indices.get_pixel(x, y)[0]) * 3;
            Rgb([
                colors.get(base).copied().unwrap_or(0),
                colors.get(base + 1).copied().unwrap_or(0),
                colors.get(base + 2).copied().unwrap_or(0),
            ])
        }),
        None => RgbImage::from_fn(indices.width(), indices.height(), |x, y| {
            let sample = indices.get_pixel(x, y)[0];
            Rgb([sample, sample, sample])
        }),
    }
}

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn execute_rgb_in_place(
    mut input: RgbImage,
    lut: &[u8],
) -> Result<DynamicImage, PilError> {
    if lut.len() != 3 * 256 {
        return Err(PilError::InternalError(
            "P Equalize RGB lookup table shape mismatch".into(),
        ));
    }
    for pixel in input.as_mut().chunks_exact_mut(3) {
        pixel[0] = lut[usize::from(pixel[0])];
        pixel[1] = lut[256 + usize::from(pixel[1])];
        pixel[2] = lut[512 + usize::from(pixel[2])];
    }
    Ok(DynamicImage::ImageRgb8(input))
}
