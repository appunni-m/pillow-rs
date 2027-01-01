//! WebAssembly SIMD128 expansion of native RGB pixels to opaque RGBA.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{RgbImage, RgbaImage};
use core::arch::wasm32::{i8x16_shuffle, i32x4_splat, v128_load, v128_or, v128_store};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) fn execute(source: &RgbImage) -> Result<RgbaImage, PilError> {
    let (pixels, bytes) = super::super::helpers::rgba::dimensions(source)?;
    let mut output = try_buffer_with_capacity(bytes)?;
    let mut blocks = source.as_raw().chunks_exact(12);
    for input in blocks.by_ref() {
        let mut padded = [0u8; 16];
        padded[..12].copy_from_slice(input);
        // SAFETY: the local input and output each contain sixteen bytes.
        unsafe {
            let rgb = v128_load(padded.as_ptr().cast());
            let rgba =
                i8x16_shuffle::<0, 1, 2, 15, 3, 4, 5, 15, 6, 7, 8, 15, 9, 10, 11, 15>(rgb, rgb);
            padded.fill(255);
            let alpha = i32x4_splat(0xff00_0000u32 as i32);
            v128_store(padded.as_mut_ptr().cast(), v128_or(rgba, alpha));
        }
        output.extend_from_slice(&padded);
    }
    for pixel in blocks.remainder().chunks_exact(3) {
        output.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    if pixels >= 4 {
        crate::compute::record_pipeline_operation_vector_blocks((pixels / 4) as u64);
        crate::compute::record_pipeline_operation_scalar_tail((pixels % 4) as u64);
        crate::compute::record_pipeline_operation_path("wasm-simd128-rgb-to-rgba");
    } else {
        crate::compute::record_pipeline_operation_path("scalar-control");
    }
    RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGBA Convert output shape mismatch".into()))
}
