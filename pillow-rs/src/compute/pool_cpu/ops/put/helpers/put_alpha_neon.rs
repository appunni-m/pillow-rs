//! NEON replacement of the alpha band in compact LA and PA storage.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

/// Retains the source's hidden physical lanes and any backing suffix.
// VERIFY: source=reviewed@2027-01-02/neon-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
#[allow(unsafe_code, reason = "the module is linked only for AArch64 NEON")]
pub(crate) fn replace_luma_alpha(
    source: &GrayAlphaImage,
    alpha: u8,
) -> Result<GrayAlphaImage, PilError> {
    let dimensions = CheckedDims::new(source.width(), source.height(), 2)?;
    let mut output = source.try_clone_owned()?;
    let hidden = output.take_hidden_pixel_lanes();
    let pixels = dimensions.total_pixels();
    let vector_pixels = pixels / 16 * 16;
    let bytes = output.as_mut();
    // SAFETY: NEON is guaranteed by the module's target configuration. The
    // checked image contains all logical pixels and each block spans 32 bytes.
    unsafe { replace_blocks(bytes.as_mut_ptr(), vector_pixels, alpha) };
    for pixel in bytes[vector_pixels * 2..pixels * 2].chunks_exact_mut(2) {
        pixel[1] = alpha;
    }
    if !output.replace_hidden_pixel_lanes(hidden) {
        return Err(PilError::InternalError(
            "PutAlpha hidden lanes mismatch".into(),
        ));
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_pixels / 16) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    Ok(output)
}

#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
// VERIFY: source=reviewed@2027-01-02/neon-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
unsafe fn replace_blocks(bytes: *mut u8, pixels: usize, alpha: u8) {
    use core::arch::aarch64 as neon;

    // SAFETY: the caller supplies complete 16-pixel blocks in writable storage.
    unsafe {
        let alpha = neon::vdupq_n_u8(alpha);
        for pixel in (0..pixels).step_by(16) {
            let block = bytes.add(pixel * 2);
            let channels = neon::vld2q_u8(block);
            neon::vst2q_u8(block, neon::uint8x16x2_t(channels.0, alpha));
        }
    }
}
