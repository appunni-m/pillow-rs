//! Native Luma8 to YCbCr conversion from the archived eight-pixel kernel.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::color::helpers::convert::native_luma_channels;
use crate::error::PilError;
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(source: &GrayImage) -> Result<(Vec<u8>, u64), PilError> {
    let (pixels, output_bytes) = super::layout::checked_layout(source, 3)?;
    let mut output = try_buffer_with_capacity(output_bytes)?;
    let mut vector_blocks = 0u64;
    for start in (0..pixels).step_by(16) {
        let active = (pixels - start).min(16);
        let mut luma = [0u8; 16];
        luma[..active].copy_from_slice(&source.as_raw()[start..start + active]);
        let block = native_luma_channels::to_ycbcr_block(luma);
        output.extend_from_slice(&block[..active * 3]);
        vector_blocks = vector_blocks.saturating_add(1);
    }
    if output.len() != output_bytes {
        return Err(PilError::InternalError(
            "Luma Convert YCbCr output shape mismatch".into(),
        ));
    }
    Ok((output, vector_blocks))
}
