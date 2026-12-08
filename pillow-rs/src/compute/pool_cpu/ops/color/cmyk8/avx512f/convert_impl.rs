//! AVX-512F CMYK-to-One conversion.

#![allow(unsafe_code)] // The operation context selects this exact AVX-512F strategy.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbaImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = dims.total_pixels();
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "CMYK-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(&selection, Mode::ImageCmyk8, 4)?;
    let vector_pixels = pixels / binary::PIXELS_PER_BLOCK * binary::PIXELS_PER_BLOCK;
    let mut output =
        CheckedDims::new_allow_empty(source.width(), source.height(), 1)?.try_alloc_buffer()?;
    // SAFETY: the exact CMYK layout and full 16-pixel blocks were validated.
    unsafe { threshold_blocks(source.as_raw(), &mut output, vector_pixels) };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.as_raw()[vector_pixels * 4..].chunks_exact(4))
    {
        let [red, green, blue] =
            crate::color::cmyk_pixel_to_rgb([pixel[0], pixel[1], pixel[2], pixel[3]]);
        let luminance = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
        *destination = if luminance >= 128_000 { u8::MAX } else { 0 };
    }
    binary::record_execution(
        vector_pixels / binary::PIXELS_PER_BLOCK,
        pixels - vector_pixels,
    );
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("CMYK-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let mask_byte = arch::_mm512_set1_epi32(0xff);
    let bias = arch::_mm512_set1_epi32(128);
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let cutoff = arch::_mm512_set1_epi32(127_999);
    // Match Default: apply the RGB-to-One threshold to the unrounded weighted
    // sum after Pillow's rounded CMYK channel scaling.
    for offset in (0..pixels).step_by(binary::PIXELS_PER_BLOCK) {
        // SAFETY: each block reads sixteen packed CMYK dwords and writes sixteen bytes.
        unsafe {
            let packed = arch::_mm512_loadu_si512(source.as_ptr().add(offset * 4).cast());
            let cyan = arch::_mm512_and_si512(packed, mask_byte);
            let magenta = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), mask_byte);
            let yellow = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), mask_byte);
            let black = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 24), mask_byte);
            let ink = arch::_mm512_sub_epi32(mask_byte, black);
            let red_product = arch::_mm512_add_epi32(arch::_mm512_mullo_epi32(cyan, ink), bias);
            let green_product =
                arch::_mm512_add_epi32(arch::_mm512_mullo_epi32(magenta, ink), bias);
            let blue_product = arch::_mm512_add_epi32(arch::_mm512_mullo_epi32(yellow, ink), bias);
            let red_scaled = arch::_mm512_srli_epi32(
                arch::_mm512_add_epi32(arch::_mm512_srli_epi32(red_product, 8), red_product),
                8,
            );
            let green_scaled = arch::_mm512_srli_epi32(
                arch::_mm512_add_epi32(arch::_mm512_srli_epi32(green_product, 8), green_product),
                8,
            );
            let blue_scaled = arch::_mm512_srli_epi32(
                arch::_mm512_add_epi32(arch::_mm512_srli_epi32(blue_product, 8), blue_product),
                8,
            );
            let red = arch::_mm512_sub_epi32(ink, red_scaled);
            let green = arch::_mm512_sub_epi32(ink, green_scaled);
            let blue = arch::_mm512_sub_epi32(ink, blue_scaled);
            let red = arch::_mm512_mullo_epi32(red, red_weight);
            let green = arch::_mm512_mullo_epi32(green, green_weight);
            let blue = arch::_mm512_mullo_epi32(blue, blue_weight);
            let luminance = arch::_mm512_add_epi32(arch::_mm512_add_epi32(red, green), blue);
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}
