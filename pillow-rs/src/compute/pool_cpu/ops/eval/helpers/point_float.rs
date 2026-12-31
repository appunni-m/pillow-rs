//! Shared native byte lookup kernel for gray-backed modes producing F samples.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{GrayImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[f64]) -> Result<RgbaImage, PilError> {
    let pixels =
        crate::checked_dims::CheckedDims::new_allow_empty(input.width(), input.height(), 1)?
            .total_pixels();
    let output_len = pixels
        .checked_mul(std::mem::size_of::<f32>())
        .ok_or_else(|| PilError::InternalError("Point F32 output size overflowed".into()))?;
    let mut raw = try_buffer_with_capacity(output_len)?;
    for &sample in input.as_raw().iter().take(pixels) {
        raw.extend_from_slice(&(lut[usize::from(sample)] as f32).to_le_bytes());
    }
    RgbaImage::from_raw(input.width(), input.height(), raw)
        .ok_or_else(|| PilError::ValueError("invalid image data".into()))
}
