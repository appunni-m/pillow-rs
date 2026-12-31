//! Native LA to YCbCr conversion from the archived eight-pixel kernel.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::color::helpers::convert::native_luma_channels;
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn convert(source: &GrayAlphaImage) -> Result<(Vec<u8>, u64), PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "LA Convert source storage did not match its dimensions".into(),
        ));
    }
    let output_bytes = dims
        .total_pixels()
        .checked_mul(3)
        .ok_or_else(|| PilError::DimensionError("YCbCr Convert output size overflowed".into()))?;
    let mut output = try_buffer_with_capacity(output_bytes)?;
    let mut vector_blocks = 0u64;
    for start in (0..dims.total_pixels()).step_by(16) {
        let active = (dims.total_pixels() - start).min(16);
        let luma = super::layout::luma_samples(source, start, active);
        let block = native_luma_channels::to_ycbcr_block(luma);
        output.extend_from_slice(&block[..active * 3]);
        vector_blocks = vector_blocks.saturating_add(1);
    }
    if output.len() != output_bytes {
        return Err(PilError::InternalError(
            "LA Convert YCbCr output shape mismatch".into(),
        ));
    }
    Ok((output, vector_blocks))
}
