//! AVX-512F constant-alpha output for premultiplied byte modes.

#![allow(unsafe_code)] // Safe entries check the selected x86 capability before vector leaves.

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use super::{record_execution, require_avx512f};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::bytes::{
    hidden_lanes::default_hidden_lanes_for_bytes,
    unpremultiply::{
        avx512f::{ALPHA_RECIPROCALS, unpremultiply_byte_lanes},
        unpremultiply_byte,
    },
};
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, Mode, RgbaImage};

const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn unpremultiply_la(
    image: &GrayAlphaImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 2)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid premultiplied LA layout".into(),
        ));
    }
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    // SAFETY: exact checked extents bound each 32-byte source and output block.
    unsafe {
        unpremultiply_la_blocks(
            image.as_raw().as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in (PIXELS_PER_BLOCK - 1..full_pixels).step_by(PIXELS_PER_BLOCK) {
        let offset = pixel * 2;
        bytes[offset] = unpremultiply_byte(image.as_raw()[offset], image.as_raw()[offset + 1]);
        bytes[offset + 1] = alpha;
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let offset = pixel * 2;
        bytes[offset] = unpremultiply_byte(image.as_raw()[offset], image.as_raw()[offset + 1]);
        bytes[offset + 1] = alpha;
    }
    let hidden_lanes = default_hidden_lanes_for_bytes(
        Mode::ImageLumaA8,
        output.as_raw(),
        dimensions.total_pixels(),
    )?;
    if !output.replace_hidden_pixel_lanes(hidden_lanes) {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha could not initialize unpremultiplied LA lanes".into(),
        ));
    }
    let blocks = full_pixels / PIXELS_PER_BLOCK;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn unpremultiply_rgba(
    image: &RgbaImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 4)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid premultiplied RGBA layout".into(),
        ));
    }
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    // SAFETY: exact checked extents bound each 64-byte source and output block.
    unsafe {
        unpremultiply_rgba_blocks(
            image.as_raw().as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let offset = pixel * 4;
        let source = image.as_raw();
        let source_alpha = source[offset + 3];
        bytes[offset] = unpremultiply_byte(source[offset], source_alpha);
        bytes[offset + 1] = unpremultiply_byte(source[offset + 1], source_alpha);
        bytes[offset + 2] = unpremultiply_byte(source[offset + 2], source_alpha);
        bytes[offset + 3] = alpha;
    }
    record_execution(
        full_pixels / PIXELS_PER_BLOCK,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn unpremultiply_la_blocks(source: *const u8, output: *mut u8, pixels: usize, alpha: u8) {
    // SAFETY: lanes 0..14 read full LA pixels; the masked last lane is restored scalarly.
    unsafe {
        let indices =
            arch::_mm512_set_epi32(30, 28, 26, 24, 22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0);
        let byte_mask = arch::_mm512_set1_epi32(255);
        let replacement_alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 8);
        for pixel in (0..pixels).step_by(PIXELS_PER_BLOCK) {
            let values = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                indices,
                source.add(pixel * 2).cast(),
                1,
            );
            let luma = arch::_mm512_and_si512(values, byte_mask);
            let source_alpha =
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(values, 8), byte_mask);
            let reciprocal =
                arch::_mm512_i32gather_epi32(source_alpha, ALPHA_RECIPROCALS.as_ptr(), 4);
            let luma = unpremultiply_byte_lanes(luma, source_alpha, reciprocal);
            let values = arch::_mm512_or_si512(luma, replacement_alpha);
            let packed = arch::_mm512_cvtepi32_epi16(values);
            arch::_mm256_storeu_si256(output.add(pixel * 2).cast(), packed);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn unpremultiply_rgba_blocks(source: *const u8, output: *mut u8, pixels: usize, alpha: u8) {
    // SAFETY: each iteration reads and writes sixteen complete RGBA pixels.
    unsafe {
        let byte_mask = arch::_mm512_set1_epi32(255);
        let replacement_alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 24);
        for pixel in (0..pixels).step_by(PIXELS_PER_BLOCK) {
            let packed = arch::_mm512_loadu_si512(source.add(pixel * 4).cast());
            let source_alpha =
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 24), byte_mask);
            let reciprocal =
                arch::_mm512_i32gather_epi32(source_alpha, ALPHA_RECIPROCALS.as_ptr(), 4);
            let red = unpremultiply_byte_lanes(
                arch::_mm512_and_si512(packed, byte_mask),
                source_alpha,
                reciprocal,
            );
            let green = unpremultiply_byte_lanes(
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask),
                source_alpha,
                reciprocal,
            );
            let blue = unpremultiply_byte_lanes(
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask),
                source_alpha,
                reciprocal,
            );
            let green = arch::_mm512_slli_epi32(green, 8);
            let blue = arch::_mm512_slli_epi32(blue, 16);
            let values = arch::_mm512_or_si512(
                arch::_mm512_or_si512(red, green),
                arch::_mm512_or_si512(blue, replacement_alpha),
            );
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}
