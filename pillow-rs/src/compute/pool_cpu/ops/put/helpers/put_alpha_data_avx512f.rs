//! AVX-512F kernels for exact mode-owned image-mask alpha strategies.

#![allow(unsafe_code)] // Runtime AVX-512F checks guard all target-feature leaves.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{GrayImage, ImageBuffer, Pixel};

pub(super) const BYTE_GROUP: usize = 16;
pub(super) const RGBA16_GROUP: usize = 8;
pub(super) const RGBA32F_GROUP: usize = 4;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(super) fn require_avx512f(
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<(), PilError> {
    if selection.selects_available_architecture(crate::compute::Architecture::Avx512F) {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "AVX-512F PutAlphaData strategy is unavailable on this CPU".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(super) fn record_execution(blocks: usize, scalar_pixels: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_pixels as u64);
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(super) fn checked_layout<P: Pixel>(
    image: &ImageBuffer<P, Vec<P::Subpixel>>,
    mask: &GrayImage,
    bytes_per_pixel: u8,
) -> Result<CheckedDims, PilError> {
    let dimensions = CheckedDims::new(image.width(), image.height(), bytes_per_pixel)?;
    let sample_count = dimensions
        .total_pixels()
        .checked_mul(usize::from(P::CHANNEL_COUNT))
        .ok_or_else(|| PilError::MemoryError("PutAlphaData sample count overflow".into()))?;
    if image.as_raw().len() != sample_count
        || mask.dimensions() != image.dimensions()
        || mask.as_raw().len() != dimensions.total_pixels()
    {
        return Err(PilError::InternalError(
            "AVX-512F PutAlphaData received an invalid typed layout".into(),
        ));
    }
    Ok(dimensions)
}

mod byte;
mod typed;

pub(crate) use byte::{
    cmyk_to_rgba, la_premultiplied_replace_alpha, luma_to_alpha, one_to_la, replace_la,
    rgb_premultiplied_replace_alpha, rgb_to_rgba, rgba_replace_alpha,
};
pub(crate) use typed::{
    luma16_to_la16, replace_la16, replace_rgba16, replace_rgba32f, rgb16_to_rgba16,
    rgb32f_to_rgba32f,
};
