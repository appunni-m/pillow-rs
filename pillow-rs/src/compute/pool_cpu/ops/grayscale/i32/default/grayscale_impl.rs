//! Original scalar sample conversion for i32.

use crate::error::PilError;
use crate::raster::{GrayImage, RgbaImage};

pub(crate) type Input = RgbaImage;
pub(crate) type Kernel<'a> = &'a Input;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Kernel<'_> {
    input
}
// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    let source = input.as_raw();
    let mut output = GrayImage::try_new(input.width(), input.height())?;
    match bytemuck::try_cast_slice::<u8, i32>(source.as_slice()) {
        Ok(values) => {
            for (destination, &value) in output.pixels_mut().zip(values) {
                destination[0] = i32::from_le(value).clamp(0, 255) as u8;
            }
        }
        Err(_) => {
            for (destination, pixel) in output.pixels_mut().zip(source.chunks_exact(4)) {
                let value = i32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
                destination[0] = value.clamp(0, 255) as u8;
            }
        }
    }
    Ok(output)
}
