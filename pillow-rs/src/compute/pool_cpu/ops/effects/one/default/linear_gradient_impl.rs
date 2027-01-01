//! Default LinearGradient implementation for the expanded Pillow `1` mode.

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::pool_cpu::ops::effects::helpers::generator::GeneratedImage;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

const WIDTH: usize = 256;
const HEIGHT: usize = 256;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute() -> Result<GeneratedImage, PilError> {
    let mut pixels = try_filled_buffer(WIDTH * HEIGHT, 0u8)?;
    for y in 1..HEIGHT {
        pixels[y * WIDTH..(y + 1) * WIDTH].fill(255);
    }
    from_pixels(pixels, 0, 0)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_vector() -> Result<GeneratedImage, PilError> {
    let mut pixels = try_filled_buffer(WIDTH * HEIGHT, 0u8)?;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for (y, row) in pixels.chunks_exact_mut(WIDTH).enumerate() {
        let value = [if y == 0 { 0 } else { 255 }];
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
    let image = GrayImage::from_raw(WIDTH as u32, HEIGHT as u32, pixels).ok_or_else(|| {
        PilError::InternalError("LinearGradient One buffer shape mismatch".into())
    })?;
    Ok(GeneratedImage {
        image: DynamicImage::One(image),
        vector_blocks,
        scalar_tail,
    })
}
