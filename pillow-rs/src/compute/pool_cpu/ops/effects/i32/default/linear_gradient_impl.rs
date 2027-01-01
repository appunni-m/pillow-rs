//! Default LinearGradient implementation for native signed I samples.

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::pool_cpu::ops::effects::helpers::generator::GeneratedImage;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

const WIDTH: usize = 256;
const HEIGHT: usize = 256;
const ROW_BYTES: usize = WIDTH * 4;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute() -> Result<GeneratedImage, PilError> {
    let mut pixels = try_filled_buffer(ROW_BYTES * HEIGHT, 0u8)?;
    for (y, row) in pixels.chunks_exact_mut(ROW_BYTES).enumerate() {
        let value = (y as i32).to_le_bytes();
        for sample in row.chunks_exact_mut(value.len()) {
            sample.copy_from_slice(&value);
        }
    }
    from_pixels(pixels, 0, 0)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_vector() -> Result<GeneratedImage, PilError> {
    let mut pixels = try_filled_buffer(ROW_BYTES * HEIGHT, 0u8)?;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for (y, row) in pixels.chunks_exact_mut(ROW_BYTES).enumerate() {
        let value = (y as i32).to_le_bytes();
        let (blocks, tail) =
            super::super::super::helpers::linear_gradient_vector::fill_pattern(row, &value)?;
        vector_blocks = vector_blocks.saturating_add(blocks);
        scalar_tail = scalar_tail.saturating_add(tail);
    }
    from_pixels(pixels, vector_blocks, scalar_tail)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn from_pixels(
    pixels: Vec<u8>,
    vector_blocks: u64,
    scalar_tail: u64,
) -> Result<GeneratedImage, PilError> {
    let image = RgbaImage::from_raw(WIDTH as u32, HEIGHT as u32, pixels)
        .ok_or_else(|| PilError::InternalError("LinearGradient I buffer shape mismatch".into()))?;
    Ok(GeneratedImage {
        image: DynamicImage::ImageI32(image),
        vector_blocks,
        scalar_tail,
    })
}
