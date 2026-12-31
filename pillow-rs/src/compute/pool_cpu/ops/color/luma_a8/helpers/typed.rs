//! Native LA to Pillow I/F conversion from luma samples without RGB expansion.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::color::helpers::convert::native_luma_numeric;
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, Mode};

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn to_i32(source: &GrayAlphaImage) -> Result<(Vec<u8>, u64), PilError> {
    let (pixels, output_bytes) = checked_layout(source)?;
    let mut output = try_buffer_with_capacity(output_bytes)?;
    let mut vector_blocks = 0u64;
    for start in (0..pixels).step_by(8) {
        let active = (pixels - start).min(8);
        let lanes = std::array::from_fn(|lane| {
            source
                .as_raw()
                .get((start + lane) * 2)
                .copied()
                .unwrap_or(0)
        });
        let block = native_luma_numeric::to_i32_bytes(lanes);
        output.extend_from_slice(&block[..active * 4]);
        vector_blocks = vector_blocks.saturating_add(1);
    }
    finish(output, output_bytes, vector_blocks, Mode::ImageI32)
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn to_f32(source: &GrayAlphaImage) -> Result<(Vec<u8>, u64), PilError> {
    let (pixels, output_bytes) = checked_layout(source)?;
    let mut output = try_buffer_with_capacity(output_bytes)?;
    let mut vector_blocks = 0u64;
    for start in (0..pixels).step_by(8) {
        let active = (pixels - start).min(8);
        let lanes = std::array::from_fn(|lane| {
            source
                .as_raw()
                .get((start + lane) * 2)
                .copied()
                .unwrap_or(0)
        });
        let block = native_luma_numeric::to_f32_bytes(lanes);
        output.extend_from_slice(&block[..active * 4]);
        vector_blocks = vector_blocks.saturating_add(1);
    }
    finish(output, output_bytes, vector_blocks, Mode::ImageF32)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn checked_layout(source: &GrayAlphaImage) -> Result<(usize, usize), PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "LA Convert source storage did not match its dimensions".into(),
        ));
    }
    let output_bytes = dims
        .total_pixels()
        .checked_mul(4)
        .ok_or_else(|| PilError::DimensionError("typed Convert output size overflowed".into()))?;
    Ok((dims.total_pixels(), output_bytes))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn finish(
    output: Vec<u8>,
    expected_bytes: usize,
    vector_blocks: u64,
    mode: Mode,
) -> Result<(Vec<u8>, u64), PilError> {
    if output.len() != expected_bytes {
        return Err(PilError::InternalError(format!(
            "LA Convert {} output shape mismatch",
            mode.pillow_name().unwrap_or("unknown")
        )));
    }
    Ok((output, vector_blocks))
}
