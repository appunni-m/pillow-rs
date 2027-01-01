//! Native four-byte to RGB layout conversion and allocation fallback.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{RgbImage, RgbaImage};

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
pub(crate) mod sse2;
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "ssse3",
    not(target_feature = "avx2")
))]
pub(crate) mod ssse3;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub(crate) mod wasm_simd128;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn dimensions(source: &RgbaImage, mode_name: &'static str) -> Result<usize, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(format!(
            "{mode_name} Convert source storage did not match its dimensions"
        )));
    }
    Ok(dimensions.total_pixels())
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn finish(
    source: &RgbaImage,
    bytes: Vec<u8>,
    mode_name: &'static str,
    blocks: u64,
) -> Result<(RgbImage, u64, usize), PilError> {
    let allocation = bytes.capacity();
    let output = RgbImage::from_raw(source.width(), source.height(), bytes).ok_or_else(|| {
        PilError::InternalError(format!("{mode_name} Convert RGB output shape mismatch"))
    })?;
    Ok((output, blocks, allocation))
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn drop_fourth_byte(
    source: &RgbaImage,
    mode_name: &'static str,
) -> Result<(RgbImage, u64, usize), PilError> {
    dimensions(source, mode_name)?;
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let mut output = try_buffer_with_capacity(dims.total_bytes())?;
    for pixel in source.as_raw().chunks_exact(4) {
        output.extend_from_slice(&pixel[..3]);
    }
    finish(source, output, mode_name, 0)
}
