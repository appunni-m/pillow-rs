//! Allocation and scalar tail support for native RGBA premultiplication.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-31; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn prepare(source: &RgbaImage) -> Result<Vec<u8>, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "RGBA Convert source storage mismatch".into(),
        ));
    }
    try_buffer_with_capacity(dims.total_bytes())
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn append_tail(source: &[u8], output: &mut Vec<u8>) {
    for pixel in source.chunks_exact(4) {
        let alpha = pixel[3];
        output.extend_from_slice(&[
            premultiply_byte(pixel[0], alpha),
            premultiply_byte(pixel[1], alpha),
            premultiply_byte(pixel[2], alpha),
            alpha,
        ]);
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn finish(
    source: &RgbaImage,
    output: Vec<u8>,
    blocks: u64,
) -> Result<DynamicImage, PilError> {
    let allocation = output.capacity();
    let image = RgbaImage::from_raw(source.width(), source.height(), output).ok_or_else(|| {
        PilError::InternalError("RGBA Convert premultiply output shape mismatch".into())
    })?;
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_path(if blocks == 0 {
        "scalar-control"
    } else {
        "vector"
    });
    crate::compute::record_pipeline_allocation(allocation);
    Ok(DynamicImage::ImageRgbPremultiplied8(image))
}
