//! Serial Equalize implementation for Pillow's native RGB mode.

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &RgbImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    let source = super::super::super::helpers::histogram::logical_byte_prefix(
        input.as_raw(),
        width,
        height,
        3,
    )
    .ok_or_else(|| PilError::InternalError("histogram RGB buffer shape mismatch".into()))?;
    if super::super::super::helpers::histogram::lut_is_identity(lut, 3) {
        return Ok(DynamicImage::ImageRgb8(input.try_clone_owned()?));
    }
    let mut output = try_filled_buffer(input.as_raw().len(), 0u8)?;
    for (source, destination) in source
        .chunks_exact(3)
        .zip(output[..source.len()].chunks_exact_mut(3))
    {
        destination[0] = lut[usize::from(source[0])];
        destination[1] = lut[256 + usize::from(source[1])];
        destination[2] = lut[512 + usize::from(source[2])];
    }
    output[source.len()..].copy_from_slice(&input.as_raw()[source.len()..]);
    let output = RgbImage::from_raw(width, height, output)
        .ok_or_else(|| PilError::InternalError("histogram RGB buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageRgb8(output))
}
