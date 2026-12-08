//! Palette-index conversion used by Pillow's Equalize RGB path.
//!
//! Pillow explicitly converts P images to RGB before histogramming and
//! returns that RGB result. Keep this mode transition because it is part of
//! the operation contract, not to share an unrelated mode implementation.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::registry::support::PaletteInput;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, RgbImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
// Equalize returns RGB for P input and drops palette transparency; map indices
// directly to that result instead of allocating an RGBA intermediate.
pub(crate) fn expand_to_rgb(
    indices: &GrayImage,
    palette: PaletteInput<'_>,
) -> Result<RgbImage, PilError> {
    let (width, height) = indices.dimensions();
    let output_dims = CheckedDims::new_allow_empty(width, height, 3)?;
    let samples = indices
        .as_raw()
        .get(..output_dims.total_pixels())
        .ok_or_else(|| PilError::InternalError("P Equalize index buffer shape mismatch".into()))?;
    let mut output = try_buffer_with_capacity(output_dims.total_bytes())?;
    if let Some(colors) = palette.rgb {
        for &sample in samples {
            let base = usize::from(sample) * 3;
            output.push(colors.get(base).copied().unwrap_or(0));
            output.push(colors.get(base + 1).copied().unwrap_or(0));
            output.push(colors.get(base + 2).copied().unwrap_or(0));
        }
    } else {
        for &sample in samples {
            output.extend_from_slice(&[sample, sample, sample]);
        }
    }
    RgbImage::from_raw(width, height, output)
        .ok_or_else(|| PilError::InternalError("P Equalize RGB buffer shape mismatch".into()))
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
