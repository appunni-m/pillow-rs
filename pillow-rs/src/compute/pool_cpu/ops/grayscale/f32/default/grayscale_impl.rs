//! Original scalar sample conversion for f32.

use crate::error::PilError;
use crate::raster::{GrayImage, RgbaImage};

pub(crate) type Input = RgbaImage;
pub(crate) type Kernel<'a> = &'a Input;

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Kernel<'_> {
    input
}
// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    let mut output = GrayImage::try_new(input.width(), input.height())?;
    for (destination, pixel) in output.pixels_mut().zip(input.as_raw().chunks_exact(4)) {
        let value = f32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
        // NO_PILLOW_SUPPORT: Pillow's F-to-L C cast is undefined for NaN;
        // Rust deterministically maps that sample to zero.
        destination[0] = value.clamp(0.0, 255.0) as u8;
    }
    Ok(output)
}
