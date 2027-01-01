//! WebAssembly SIMD128 native RGBA/RGBX to packed RGB.

use super::{dimensions, finish};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{RgbImage, RgbaImage};
use core::arch::wasm32::{i8x16_shuffle, v128_load, v128_store};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(
    source: &RgbaImage,
    mode: &'static str,
) -> Result<(RgbImage, u64, usize), PilError> {
    let pixels = dimensions(source, mode)?;
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let mut output = try_buffer_with_capacity(dims.total_bytes())?;
    let mut blocks = source.as_raw().chunks_exact(16);
    for input in blocks.by_ref() {
        let mut bytes = [0u8; 16];
        // SAFETY: both input and local output contain sixteen accessible bytes.
        unsafe {
            let pixels = v128_load(input.as_ptr().cast());
            let packed =
                i8x16_shuffle::<0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, 0, 0, 0, 0>(pixels, pixels);
            v128_store(bytes.as_mut_ptr().cast(), packed);
        }
        output.extend_from_slice(&bytes[..12]);
    }
    for pixel in blocks.remainder().chunks_exact(4) {
        output.extend_from_slice(&pixel[..3]);
    }
    finish(source, output, mode, (pixels / 4) as u64)
}
