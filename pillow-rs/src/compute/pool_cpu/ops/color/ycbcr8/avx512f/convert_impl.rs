//! AVX-512F YCbCr-to-One conversion.

#![allow(unsafe_code)] // The operation context selects this exact AVX-512F strategy.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode, RgbImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "YCbCr-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(&selection, Mode::ImageYCbCr8, 3)?;
    let pixels = dimensions.total_pixels();
    let blocks = pixels / binary::PIXELS_PER_BLOCK;
    let vector_pixels = blocks * binary::PIXELS_PER_BLOCK;
    let mut output =
        CheckedDims::new_allow_empty(source.width(), source.height(), 1)?.try_alloc_buffer()?;
    // SAFETY: exact three-byte storage and full blocks are validated above;
    // the AVX gather masks keep every vector read within its 48-byte block.
    unsafe { threshold_blocks(source.as_raw(), &mut output, blocks) };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.as_raw()[vector_pixels * 3..].chunks_exact(3))
    {
        let rgb = crate::color::ycbcr_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = binary::threshold_rgb_triplet(&rgb);
    }
    binary::record_execution(blocks, blocks + pixels - vector_pixels);
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("YCbCr-to-One output shape mismatch".into()))
}

/// Converts fifteen packed YCbCr pixels per block and handles the last pixel scalarly.
///
/// # Safety
/// AVX-512F must be available. `source` and `output` must cover at least
/// `blocks * 48` and `blocks * 16` bytes respectively. Gather lane 15 is
/// masked off before scalar processing.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    let offsets =
        arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let cutoff = arch::_mm512_set1_epi32(127_999);
    for block in 0..blocks {
        let pixel_offset = block * binary::PIXELS_PER_BLOCK;
        let byte_offset = pixel_offset * 3;
        // SAFETY: lanes 0..14 read four bytes at offsets 0, 3, ..., 42;
        // lane 15 is masked off. All source and table lanes remain in bounds.
        unsafe {
            let (red, green, blue) = ycbcr_rgb_lanes(source, byte_offset, offsets, byte_mask);
            let luminance = arch::_mm512_add_epi32(
                arch::_mm512_add_epi32(
                    arch::_mm512_mullo_epi32(red, red_weight),
                    arch::_mm512_mullo_epi32(green, green_weight),
                ),
                arch::_mm512_mullo_epi32(blue, blue_weight),
            );
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(pixel_offset), mask);
        }
        let last_pixel = &source[byte_offset + 45..byte_offset + 48];
        let rgb = crate::color::ycbcr_pixel_to_rgb(last_pixel[0], last_pixel[1], last_pixel[2]);
        output[pixel_offset + 15] = binary::threshold_rgb_triplet(&rgb);
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
/// Converts the first fifteen packed YCbCr pixels of one block into RGB dword lanes.
///
/// # Safety
/// AVX-512F must be available. `source[byte_offset..]` must cover 48 bytes;
/// the masked gathers read four bytes at offsets 0 through 42, and each byte
/// component is a valid index into the initialized 256-entry conversion tables.
#[target_feature(enable = "avx512f")]
pub(super) unsafe fn ycbcr_rgb_lanes(
    source: &[u8],
    byte_offset: usize,
    offsets: arch::__m512i,
    byte_mask: arch::__m512i,
) -> (arch::__m512i, arch::__m512i, arch::__m512i) {
    let active_lanes = 0x7fff;
    // SAFETY: the caller guarantees a complete 48-byte source block. The mask
    // excludes lane 15, so every four-byte source gather remains in bounds.
    unsafe {
        let base = source.as_ptr().add(byte_offset).cast::<i32>();
        let packed = arch::_mm512_mask_i32gather_epi32(
            arch::_mm512_setzero_si512(),
            active_lanes,
            offsets,
            base,
            1,
        );
        let y = arch::_mm512_and_si512(packed, byte_mask);
        let cb = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
        let cr = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
        let red_table =
            arch::_mm512_i32gather_epi32(cr, crate::color::YCBCR_TO_RGB_R_CR.as_ptr(), 4);
        let green_cb_table =
            arch::_mm512_i32gather_epi32(cb, crate::color::YCBCR_TO_RGB_G_CB.as_ptr(), 4);
        let green_cr_table =
            arch::_mm512_i32gather_epi32(cr, crate::color::YCBCR_TO_RGB_G_CR.as_ptr(), 4);
        let blue_table =
            arch::_mm512_i32gather_epi32(cb, crate::color::YCBCR_TO_RGB_B_CB.as_ptr(), 4);
        let red = clamp_rgb(arch::_mm512_add_epi32(
            y,
            arch::_mm512_srai_epi32::<6>(red_table),
        ));
        let green_delta =
            arch::_mm512_srai_epi32(arch::_mm512_add_epi32(green_cb_table, green_cr_table), 6);
        let green = clamp_rgb(arch::_mm512_add_epi32(y, green_delta));
        let blue = clamp_rgb(arch::_mm512_add_epi32(
            y,
            arch::_mm512_srai_epi32::<6>(blue_table),
        ));
        (red, green, blue)
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
/// Clamps sixteen AVX-512F dword lanes to the RGB byte range.
///
/// # Safety
/// AVX-512F must be available.
#[target_feature(enable = "avx512f")]
unsafe fn clamp_rgb(value: arch::__m512i) -> arch::__m512i {
    // SAFETY: the caller enters this helper only from the AVX-512F block leaf.
    unsafe {
        arch::_mm512_min_epi32(
            arch::_mm512_max_epi32(value, arch::_mm512_setzero_si512()),
            arch::_mm512_set1_epi32(255),
        )
    }
}
