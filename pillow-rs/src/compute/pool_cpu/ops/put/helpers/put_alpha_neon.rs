//! NEON replacement of the alpha band in compact LA and PA storage.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, RgbaImage};

/// Replaces the fourth byte in each packed pixel, writing directly to output.
// VERIFY: source=reviewed@2027-01-02/neon-rgba-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
#[allow(unsafe_code, reason = "the module is linked only for AArch64 NEON")]
pub(crate) fn replace_rgba_alpha(source: &RgbaImage, alpha: u8) -> Result<RgbaImage, PilError> {
    let dimensions = CheckedDims::new(source.width(), source.height(), 4)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "Invalid RGBA PutAlpha layout".into(),
        ));
    }
    let pixels = dimensions.total_pixels();
    let vector_pixels = pixels / 4 * 4;
    let mut output = crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity(
        dimensions.total_bytes(),
    )?;
    // SAFETY: the exact source extent and reserved output cover all complete
    // four-pixel blocks. The leaf initializes those bytes before setting len.
    unsafe { replace_rgba_blocks(source.as_raw(), vector_pixels, alpha, &mut output) };
    for pixel in source.as_raw()[vector_pixels * 4..].chunks_exact(4) {
        output.extend_from_slice(&[pixel[0], pixel[1], pixel[2], alpha]);
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_pixels / 4) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGBA PutAlpha output shape mismatch".into()))
}

#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
// VERIFY: source=reviewed@2027-01-02/neon-rgba-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
unsafe fn replace_rgba_blocks(source: &[u8], pixels: usize, alpha: u8, output: &mut Vec<u8>) {
    use core::arch::aarch64 as neon;

    // SAFETY: each iteration reads and initializes 16 bytes within the spans
    // checked by the caller. The masks follow native byte order.
    unsafe {
        let mask =
            neon::vreinterpretq_u8_u32(neon::vdupq_n_u32(u32::from_ne_bytes([255, 255, 255, 0])));
        let alpha =
            neon::vreinterpretq_u8_u32(neon::vdupq_n_u32(u32::from_ne_bytes([0, 0, 0, alpha])));
        let destination = output.as_mut_ptr();
        for pixel in (0..pixels).step_by(4) {
            let input = neon::vld1q_u8(source.as_ptr().add(pixel * 4));
            let result = neon::vorrq_u8(neon::vandq_u8(input, mask), alpha);
            neon::vst1q_u8(destination.add(pixel * 4), result);
        }
        output.set_len(pixels * 4);
    }
}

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

/// Interleaves RGB and the selected mask without an intermediate image.
// VERIFY: source=reviewed@2027-01-02/neon-rgb-mask; parity=pass@native-arm64-putalpha-mask-boundaries; benchmark=fail@native-arm64-putalpha-mask-1024x768
pub(crate) fn rgb_mask(
    input: super::put_alpha_data_vector::NativeInput<'_, crate::raster::Rgb<u8>>,
) -> Result<RgbaImage, PilError> {
    let dimensions = CheckedDims::new(input.image.width(), input.image.height(), 4)?;
    input.mask.with_samples(
        |mask| rgb_mask_samples::<true>(input.image, mask, dimensions.total_bytes()),
        |mask| rgb_mask_samples::<false>(input.image, mask, dimensions.total_bytes()),
    )
}

// VERIFY: source=reviewed@2027-01-02/neon-rgb-mask; parity=pass@native-arm64-putalpha-mask-boundaries; benchmark=fail@native-arm64-putalpha-mask-1024x768
#[allow(unsafe_code, reason = "the module is linked only for AArch64 NEON")]
fn rgb_mask_samples<const ONE: bool>(
    source: &crate::raster::RgbImage,
    mask: &[u8],
    output_bytes: usize,
) -> Result<RgbaImage, PilError> {
    let pixels = output_bytes / 4;
    let vector_pixels = pixels / 16 * 16;
    let mut output =
        crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity(output_bytes)?;
    // SAFETY: NativeInput checked the source and mask extents. Every block
    // reads 48 source bytes and 16 mask bytes and initializes 64 output bytes.
    unsafe { rgb_mask_blocks::<ONE>(source.as_raw(), mask, vector_pixels, &mut output) };
    output.extend(
        source.as_raw()[vector_pixels * 3..]
            .chunks_exact(3)
            .zip(&mask[vector_pixels..])
            .flat_map(|(pixel, alpha)| {
                [
                    pixel[0],
                    pixel[1],
                    pixel[2],
                    super::alpha_mask::normalize_sample::<ONE>(*alpha),
                ]
            }),
    );
    crate::compute::record_pipeline_operation_vector_blocks((vector_pixels / 16) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB PutAlphaData output shape mismatch".into()))
}

#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
// VERIFY: source=reviewed@2027-01-02/neon-rgb-table-mask; parity=pass@native-arm64-putalpha-table-mask-boundaries; benchmark=fail@native-arm64-putalpha-table-rgb-mask-1024x768
unsafe fn rgb_mask_blocks<const ONE: bool>(
    source: &[u8],
    mask: &[u8],
    pixels: usize,
    output: &mut Vec<u8>,
) {
    use core::arch::aarch64 as neon;

    // SAFETY: the caller checks the input extents and reserves all output.
    // Each iteration initializes its complete output block before set_len.
    unsafe {
        const INDICES: [[u8; 16]; 4] = [
            [0, 1, 2, 255, 3, 4, 5, 255, 6, 7, 8, 255, 9, 10, 11, 255],
            [
                12, 13, 14, 255, 15, 16, 17, 255, 18, 19, 20, 255, 21, 22, 23, 255,
            ],
            [
                24, 25, 26, 255, 27, 28, 29, 255, 30, 31, 32, 255, 33, 34, 35, 255,
            ],
            [
                36, 37, 38, 255, 39, 40, 41, 255, 42, 43, 44, 255, 45, 46, 47, 255,
            ],
        ];
        let indices = INDICES.map(|index| neon::vld1q_u8(index.as_ptr()));
        let destination = output.as_mut_ptr();
        for pixel in (0..pixels).step_by(16) {
            let block = source.as_ptr().add(pixel * 3);
            let rgb = neon::uint8x16x3_t(
                neon::vld1q_u8(block),
                neon::vld1q_u8(block.add(16)),
                neon::vld1q_u8(block.add(32)),
            );
            let alpha = neon::vld1q_u8(mask.as_ptr().add(pixel));
            let alpha_blocks = expand_alpha::<ONE>(alpha);
            for index in 0..4 {
                let color = neon::vqtbl3q_u8(rgb, indices[index]);
                let result = neon::vorrq_u8(color, alpha_blocks[index]);
                neon::vst1q_u8(destination.add(pixel * 4 + index * 16), result);
            }
        }
        output.set_len(pixels * 4);
    }
}

#[inline]
#[target_feature(enable = "neon")]
// VERIFY: source=reviewed@2027-01-02/neon-expand-mask; parity=pass@native-arm64-putalpha-table-mask-boundaries; benchmark=pass@native-arm64-putalpha-table-rgba-mask-1024x768
fn expand_alpha<const ONE: bool>(
    mut alpha: core::arch::aarch64::uint8x16_t,
) -> [core::arch::aarch64::uint8x16_t; 4] {
    use core::arch::aarch64 as neon;

    let zero = neon::vdupq_n_u8(0);
    if ONE {
        alpha = neon::vcgtq_u8(alpha, zero);
    }
    let low = neon::vreinterpretq_u16_u8(neon::vzip1q_u8(zero, alpha));
    let high = neon::vreinterpretq_u16_u8(neon::vzip2q_u8(zero, alpha));
    [
        neon::vreinterpretq_u8_u16(neon::vzip1q_u16(neon::vreinterpretq_u16_u8(zero), low)),
        neon::vreinterpretq_u8_u16(neon::vzip2q_u16(neon::vreinterpretq_u16_u8(zero), low)),
        neon::vreinterpretq_u8_u16(neon::vzip1q_u16(neon::vreinterpretq_u16_u8(zero), high)),
        neon::vreinterpretq_u8_u16(neon::vzip2q_u16(neon::vreinterpretq_u16_u8(zero), high)),
    ]
}

/// Replaces alpha in packed RGBA or RGBX while retaining all other bytes.
// VERIFY: source=reviewed@2027-01-02/neon-rgba-table-mask; parity=pass@native-arm64-putalpha-table-mask-boundaries; benchmark=pass@native-arm64-putalpha-table-rgba-mask-1024x768
pub(crate) fn rgba_mask(
    input: super::put_alpha_data_vector::NativeInput<'_, crate::raster::Rgba<u8>>,
) -> Result<RgbaImage, PilError> {
    input.mask.with_samples(
        |mask| rgba_mask_samples::<true>(input.image, mask),
        |mask| rgba_mask_samples::<false>(input.image, mask),
    )
}

// VERIFY: source=reviewed@2027-01-02/neon-rgba-table-mask; parity=pass@native-arm64-putalpha-table-mask-boundaries; benchmark=pass@native-arm64-putalpha-table-rgba-mask-1024x768
#[allow(unsafe_code, reason = "the module is linked only for AArch64 NEON")]
fn rgba_mask_samples<const ONE: bool>(
    source: &RgbaImage,
    mask: &[u8],
) -> Result<RgbaImage, PilError> {
    let dimensions = CheckedDims::new(source.width(), source.height(), 4)?;
    let pixels = dimensions.total_pixels();
    let vector_pixels = pixels / 16 * 16;
    let mut output = source.try_clone_owned()?;
    let bytes = output.as_mut();
    // SAFETY: NativeInput checked the source and mask extents; the clone has
    // the same extent and each block covers 16 complete RGBA pixels.
    unsafe { rgba_mask_blocks::<ONE>(bytes, mask, vector_pixels) };
    for (pixel, alpha) in bytes[vector_pixels * 4..]
        .chunks_exact_mut(4)
        .zip(&mask[vector_pixels..])
    {
        pixel[3] = super::alpha_mask::normalize_sample::<ONE>(*alpha);
    }
    crate::compute::record_pipeline_operation_vector_blocks((vector_pixels / 16) as u64);
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    Ok(output)
}

#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
// VERIFY: source=reviewed@2027-01-02/neon-rgba-table-mask; parity=pass@native-arm64-putalpha-table-mask-boundaries; benchmark=pass@native-arm64-putalpha-table-rgba-mask-1024x768
unsafe fn rgba_mask_blocks<const ONE: bool>(bytes: &mut [u8], mask: &[u8], pixels: usize) {
    use core::arch::aarch64 as neon;

    // SAFETY: the caller supplies complete writable blocks and matching masks.
    unsafe {
        let keep =
            neon::vreinterpretq_u8_u32(neon::vdupq_n_u32(u32::from_ne_bytes([255, 255, 255, 0])));
        for pixel in (0..pixels).step_by(16) {
            let block = bytes.as_mut_ptr().add(pixel * 4);
            let alpha_blocks = expand_alpha::<ONE>(neon::vld1q_u8(mask.as_ptr().add(pixel)));
            for (index, alpha_block) in alpha_blocks.into_iter().enumerate() {
                let destination = block.add(index * 16);
                let color = neon::vld1q_u8(destination);
                let result = neon::vorrq_u8(neon::vandq_u8(color, keep), alpha_block);
                neon::vst1q_u8(destination, result);
            }
        }
    }
}
