//! Native NEON projection of little-endian F samples into L bytes.

#![allow(unsafe_code)] // The enclosing module requires little-endian AArch64 NEON.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{GrayImage, RgbaImage};

const BLOCK_PIXELS: usize = 16;

// VERIFY: source=reviewed@2027-01-02/neon-f-l; parity=pass@2027-01-02/native-f-l; benchmark=pass@2027-01-02/arm64-convert-f-l
pub(crate) fn execute(input: &RgbaImage) -> Result<GrayImage, PilError> {
    execute_with_path(input, "neon-f32-grayscale")
}

// VERIFY: source=reviewed@2027-01-02/neon-f-l; parity=pass@2027-01-02/native-f-l; benchmark=pass@2027-01-02/arm64-convert-f-l
pub(crate) fn execute_with_path(
    input: &RgbaImage,
    path: &'static str,
) -> Result<GrayImage, PilError> {
    let dims = CheckedDims::new_allow_empty(input.width(), input.height(), 4)?;
    let source = input.as_raw().get(..dims.total_bytes()).ok_or_else(|| {
        PilError::InternalError("F-to-L NEON source storage does not match dimensions".into())
    })?;
    let mut output = GrayImage::try_new(input.width(), input.height())?;
    let vector_pixels = dims.total_pixels() / BLOCK_PIXELS * BLOCK_PIXELS;
    let destination = output.as_mut();
    // SAFETY: each block contains 16 complete F samples and 16 output bytes.
    unsafe {
        convert_blocks(
            &source[..vector_pixels * 4],
            &mut destination[..vector_pixels],
        )
    };
    for (target, bytes) in destination[vector_pixels..]
        .iter_mut()
        .zip(source[vector_pixels * 4..].chunks_exact(4))
    {
        let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        *target = value.clamp(0.0, 255.0) as u8;
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_pixels / BLOCK_PIXELS) as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (dims.total_pixels() - vector_pixels) as u64,
    );
    crate::compute::record_pipeline_operation_path(path);
    Ok(output)
}

/// Project complete blocks with the same saturating, truncating cast as Rust.
///
/// # Safety
/// The enclosing module requires NEON and little-endian storage. The input
/// contains four bytes per output byte and the output length is divisible by 16.
// VERIFY: source=reviewed@2027-01-02/neon-f-l; parity=pass@2027-01-02/native-f-l; benchmark=pass@2027-01-02/arm64-convert-f-l
unsafe fn convert_blocks(source: &[u8], output: &mut [u8]) {
    use core::arch::aarch64::{
        vcombine_u8, vcombine_u16, vcvtq_u32_f32, vdupq_n_u32, vld1q_u8, vminq_u32, vmovn_u16,
        vmovn_u32, vreinterpretq_f32_u8, vst1q_u8,
    };
    // SAFETY: this module requires AArch64 NEON.
    let maximum = unsafe { vdupq_n_u32(255) };
    for (src, dst) in source
        .chunks_exact(64)
        .zip(output.chunks_exact_mut(BLOCK_PIXELS))
    {
        // SAFETY: the slices contain one full block and byte loads need no alignment.
        unsafe {
            let first = vcvtq_u32_f32(vreinterpretq_f32_u8(vld1q_u8(src.as_ptr())));
            let second = vcvtq_u32_f32(vreinterpretq_f32_u8(vld1q_u8(src.as_ptr().add(16))));
            let third = vcvtq_u32_f32(vreinterpretq_f32_u8(vld1q_u8(src.as_ptr().add(32))));
            let fourth = vcvtq_u32_f32(vreinterpretq_f32_u8(vld1q_u8(src.as_ptr().add(48))));
            let low = vcombine_u16(
                vmovn_u32(vminq_u32(first, maximum)),
                vmovn_u32(vminq_u32(second, maximum)),
            );
            let high = vcombine_u16(
                vmovn_u32(vminq_u32(third, maximum)),
                vmovn_u32(vminq_u32(fourth, maximum)),
            );
            vst1q_u8(
                dst.as_mut_ptr(),
                vcombine_u8(vmovn_u16(low), vmovn_u16(high)),
            );
        }
    }
}
