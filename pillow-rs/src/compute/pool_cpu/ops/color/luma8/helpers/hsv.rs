//! Native Luma8 to HSV conversion using the shared RGB shuffle layout.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::color::helpers::convert::native_luma_channels;
use crate::error::PilError;
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(source: &GrayImage) -> Result<(Vec<u8>, u64), PilError> {
    let (pixels, output_bytes) = super::layout::checked_layout(source, 3)?;
    let mut blocks = try_buffer_with_capacity(pixels.div_ceil(16))?;
    let mut vector_blocks = 0u64;
    for start in (0..pixels).step_by(16) {
        let active_pixels = (pixels - start).min(16);
        let mut lanes = [0u8; 16];
        lanes[..active_pixels].copy_from_slice(&source.as_raw()[start..start + active_pixels]);
        blocks.push(native_luma_channels::to_hsv_block(lanes));
        vector_blocks = vector_blocks.saturating_add(1);
    }
    let mut output = blocks.into_flattened();
    output.truncate(output_bytes);
    if output.len() != output_bytes {
        return Err(PilError::InternalError(
            "Luma Convert HSV output shape mismatch".into(),
        ));
    }
    Ok((output, vector_blocks))
}
