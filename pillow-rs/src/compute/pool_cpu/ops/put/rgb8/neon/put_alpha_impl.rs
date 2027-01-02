//! Original constant-alpha vector implementation compiled for `Neon`.

use super::super::default::put_alpha_impl as scalar;
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

pub(crate) type Kernel<'a> = scalar::Kernel<'a>;

// VERIFY: source=reviewed@2027-01-02/neon-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
#[inline]
pub(crate) fn prepare(input: scalar::Kernel<'_>) -> Kernel<'_> {
    input
}

// VERIFY: source=reviewed@2027-01-02/neon-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
#[allow(
    unsafe_code,
    reason = "the selected NEON strategy establishes the feature precondition"
)]
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    let source = input.image;
    let dimensions = CheckedDims::new(source.width(), source.height(), 3)?;
    let output_dimensions = CheckedDims::new(source.width(), source.height(), 4)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "Invalid RGB PutAlpha layout".into(),
        ));
    }
    let pixels = dimensions.total_pixels();
    let vector_pixels = pixels / 16 * 16;
    let mut output = try_buffer_with_capacity(output_dimensions.total_bytes())?;
    // SAFETY: this strategy is selected only for NEON. The source extent and
    // destination capacity cover every complete sixteen-pixel block.
    unsafe { expand_rgb(source.as_raw(), vector_pixels, input.alpha, &mut output) };
    for pixel in vector_pixels..pixels {
        let offset = pixel * 3;
        output.extend_from_slice(&[
            source.as_raw()[offset],
            source.as_raw()[offset + 1],
            source.as_raw()[offset + 2],
            input.alpha,
        ]);
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_pixels / 16) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB PutAlpha output shape mismatch".into()))?;
    Ok(DynamicImage::ImageRgba8(image))
}

/// Expands complete RGB blocks into reserved, initially empty output storage.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
// VERIFY: source=reviewed@2027-01-02/neon-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
unsafe fn expand_rgb(source: &[u8], pixels: usize, alpha: u8, output: &mut Vec<u8>) {
    use core::arch::aarch64 as neon;

    // SAFETY: the caller checks the full source extent and reserves four
    // destination bytes per pixel. Each iteration reads 48 and writes 64 bytes.
    unsafe {
        let alpha = neon::vdupq_n_u8(alpha);
        let destination = output.as_mut_ptr();
        for pixel in (0..pixels).step_by(16) {
            let rgb = neon::vld3q_u8(source.as_ptr().add(pixel * 3));
            neon::vst4q_u8(
                destination.add(pixel * 4),
                neon::uint8x16x4_t(rgb.0, rgb.1, rgb.2, alpha),
            );
        }
        output.set_len(pixels * 4);
    }
}
