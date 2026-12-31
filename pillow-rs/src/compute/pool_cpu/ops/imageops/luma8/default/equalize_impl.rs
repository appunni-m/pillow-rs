//! Serial Equalize implementation for Pillow's native L mode.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    let source = super::super::super::helpers::histogram::logical_byte_prefix(
        input.as_raw(),
        width,
        height,
        1,
    )
    .ok_or_else(|| PilError::InternalError("equalize L buffer shape mismatch".into()))?;
    if super::super::super::helpers::histogram::lut_is_identity(lut, 1) {
        return Ok(DynamicImage::ImageLuma8(input.try_clone_owned()?));
    }
    let mut output = try_buffer_with_capacity(input.as_raw().len())?;
    output.extend(source.iter().map(|&sample| lut[usize::from(sample)]));
    output.extend_from_slice(&input.as_raw()[source.len()..]);
    let output = GrayImage::from_raw(width, height, output)
        .ok_or_else(|| PilError::InternalError("equalize L buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageLuma8(output))
}
