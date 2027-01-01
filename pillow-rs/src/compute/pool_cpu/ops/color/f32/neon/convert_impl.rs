//! Native NEON F-to-I conversion.

#![allow(unsafe_code)] // The module requires little-endian AArch64 NEON.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2027-01-02/neon-f-i; parity=pass@2027-01-02/native-f-i; benchmark=pass@2027-01-02/arm64-f-i-focused
pub(crate) fn to_i32(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let input = source.as_raw().get(..dims.total_bytes()).ok_or_else(|| {
        PilError::InternalError("F-to-I source storage does not match dimensions".into())
    })?;
    let mut output = dims.try_alloc_buffer()?;
    let blocks = dims.total_pixels() / 4;
    let vector_bytes = blocks * 16;
    // SAFETY: this module requires NEON and little-endian storage. Each
    // disjoint slice contains complete 16-byte blocks of initialized data.
    unsafe { convert_blocks(&input[..vector_bytes], &mut output[..vector_bytes]) };
    for (src, dst) in input[vector_bytes..]
        .chunks_exact(4)
        .zip(output[vector_bytes..].chunks_exact_mut(4))
    {
        let sample = f32::from_le_bytes([src[0], src[1], src[2], src[3]]) as i32;
        dst.copy_from_slice(&sample.to_le_bytes());
    }
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail((dims.total_pixels() % 4) as u64);
    RgbaImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::ImageI32)
        .ok_or_else(|| PilError::InternalError("F-to-I output shape mismatch".into()))
}

/// Convert complete four-sample blocks with Rust's saturating cast semantics.
///
/// # Safety
/// Both slices must have equal lengths divisible by 16. The enclosing module
/// requires NEON and little-endian AArch64 storage.
// VERIFY: source=reviewed@2027-01-02/neon-f-i; parity=pending; benchmark=pending
unsafe fn convert_blocks(input: &[u8], output: &mut [u8]) {
    use core::arch::aarch64::{
        vcvtq_s32_f32, vld1q_u8, vreinterpretq_f32_u8, vreinterpretq_u8_s32, vst1q_u8,
    };
    for (src, dst) in input.chunks_exact(16).zip(output.chunks_exact_mut(16)) {
        // SAFETY: each slice has 16 bytes and byte loads/stores need no stronger
        // alignment. FCVTZS truncates, saturates and maps NaN to zero.
        unsafe {
            let samples = vreinterpretq_f32_u8(vld1q_u8(src.as_ptr()));
            let converted = vreinterpretq_u8_s32(vcvtq_s32_f32(samples));
            vst1q_u8(dst.as_mut_ptr(), converted);
        }
    }
}
