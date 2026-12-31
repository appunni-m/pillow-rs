//! Native Y extraction with the preserved portable packed-word loop.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{GrayImage, RgbImage};

pub(crate) type Input = RgbImage;
pub(crate) type Kernel<'a> = &'a Input;
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn logical_source(input: &Input) -> Result<&[u8], PilError> {
    let dimensions = CheckedDims::new_allow_empty(input.width(), input.height(), 3)?;
    input
        .as_raw()
        .get(..dimensions.total_bytes())
        .ok_or_else(|| {
            PilError::InternalError("YCbCr grayscale source storage is too short".into())
        })
}
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    if let Some(output) = native_ycbcr_luma(input)? {
        return Ok(output);
    }
    let dimensions = CheckedDims::new_allow_empty(input.width(), input.height(), 1)?;
    let mut output = try_buffer_with_capacity(dimensions.total_pixels())?;
    output.extend(
        input
            .pixels()
            .take(dimensions.total_pixels())
            .map(|pixel| pixel[0]),
    );
    super::super::super::helpers::luma::finish(input.width(), input.height(), output)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
fn native_ycbcr_luma(source: &RgbImage) -> Result<Option<crate::raster::GrayImage>, PilError> {
    let Ok(dims) = CheckedDims::new(source.width(), source.height(), 3) else {
        return Ok(None);
    };
    let pixels = dims.total_pixels();
    if pixels == 0 || source.as_raw().len() < dims.total_bytes() {
        return Ok(None);
    }
    // Default execution uses the original bounded portable word path. The
    // architecture strategies own optional vector kernels; complete groups
    // and this scalar tail preserve source ownership and materialization.
    let output = native_ycbcr_luma_packed_blocks(&source.as_raw()[..dims.total_bytes()], pixels)?;
    crate::compute::record_pipeline_allocation(pixels);
    Ok(crate::raster::GrayImage::from_raw(
        source.width(),
        source.height(),
        output,
    ))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Extract four Y samples per block using bounded word loads and stores. Each
/// complete block is exactly twelve bytes, so the loads stay within the source
/// allocation. The remainder contains complete three-byte pixels only.
fn native_ycbcr_luma_packed_blocks(source: &[u8], pixels: usize) -> Result<Vec<u8>, PilError> {
    let mut packed = try_buffer_with_capacity::<[u8; 4]>(pixels.div_ceil(4))?;
    let mut blocks = source.chunks_exact(12);
    packed.extend(blocks.by_ref().map(|block| {
        let first = u32::from_le_bytes(
            block[0..4]
                .try_into()
                .expect("a complete YCbCr block has four bytes"),
        );
        let second = u32::from_le_bytes(
            block[4..8]
                .try_into()
                .expect("a complete YCbCr block has four bytes"),
        );
        let third = u32::from_le_bytes(
            block[8..12]
                .try_into()
                .expect("a complete YCbCr block has four bytes"),
        );
        [
            first as u8,
            (first >> 24) as u8,
            (second >> 16) as u8,
            (third >> 8) as u8,
        ]
    }));
    let remainder = blocks.remainder();
    if !remainder.is_empty() {
        let mut tail = [0; 4];
        for (pixel, luma) in remainder.chunks_exact(3).zip(&mut tail) {
            *luma = pixel[0];
        }
        packed.push(tail);
    }
    // `[u8; 4]` has byte alignment, so flattening reuses this allocation.
    let mut output = packed.into_flattened();
    output.truncate(pixels);
    debug_assert_eq!(output.len(), pixels);
    Ok(output)
}
