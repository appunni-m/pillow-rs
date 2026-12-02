//! Serial Autocontrast implementation for Pillow's native L mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 {
        return Ok(DynamicImage::ImageLuma8(input.clone()));
    }
    let source = input.as_raw();
    let pixel_bytes = crate::checked_dims::CheckedDims::new(width, height, 1)?.total_bytes();
    if source.len() < pixel_bytes {
        return Err(PilError::InternalError(
            "autocontrast L buffer shorter than image dimensions".into(),
        ));
    }
    if super::super::super::helpers::histogram::lut_is_identity(lut, 1) {
        return Ok(DynamicImage::ImageLuma8(input.clone()));
    }
    let source = &source[..pixel_bytes];
    let mut output = input.clone();
    let destination = &mut output.as_mut()[..pixel_bytes];
    if let Some(tables) = super::super::super::helpers::histogram::native_luma_lut_tables(lut) {
        for (source_row, destination_row) in source
            .chunks_exact(width as usize)
            .zip(destination.chunks_exact_mut(width as usize))
        {
            super::super::super::helpers::histogram::apply_native_luma_lut_row(
                source_row,
                destination_row,
                &tables,
            );
        }
    } else {
        for (destination, &sample) in destination.iter_mut().zip(source) {
            *destination = lut[usize::from(sample)];
        }
    }
    Ok(DynamicImage::ImageLuma8(output))
}
