//! Convert four-byte pixels to opaque RGBX storage.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::RgbaImage;

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod neon;
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
mod sse2;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod wasm_simd128;

// VERIFY: source=reviewed@2026-12-31; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage) -> Result<RgbaImage, PilError> {
    let pixels = (source.width() as usize)
        .checked_mul(source.height() as usize)
        .ok_or_else(|| PilError::DimensionError("RGBA Convert dimensions overflowed".into()))?;
    let expected = pixels
        .checked_mul(4)
        .ok_or_else(|| PilError::DimensionError("RGBA Convert source size overflowed".into()))?;
    if source.as_raw().len() != expected {
        return Err(PilError::InternalError(
            "RGBA Convert source storage did not match its dimensions".into(),
        ));
    }
    let mut output = try_buffer_with_capacity(expected)?;
    let blocks = append(source.as_raw(), &mut output);
    if blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
    } else {
        crate::compute::record_pipeline_operation_vector_blocks(blocks);
        crate::compute::record_pipeline_operation_scalar_tail((pixels % 4) as u64);
        crate::compute::record_pipeline_operation_path("vector");
    }
    RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGBX Convert output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn append(source: &[u8], output: &mut Vec<u8>) -> u64 {
    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ))]
    return sse2::append(source, output);
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    return neon::append(source, output);
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    return wasm_simd128::append(source, output);
    #[cfg(not(any(
        all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2"
        ),
        all(target_arch = "aarch64", target_feature = "neon"),
        all(target_arch = "wasm32", target_feature = "simd128")
    )))]
    {
        append_tail(source, output);
        0
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn append_tail(source: &[u8], output: &mut Vec<u8>) {
    for pixel in source.chunks_exact(4) {
        output.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
}
