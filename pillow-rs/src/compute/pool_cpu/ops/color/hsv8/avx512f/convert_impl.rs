//! AVX-512F HSV channel lanes and Convert-to-One conversion.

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

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &RgbImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "HSV-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(&selection, Mode::ImageHsv8, 3)?;
    let pixels = dimensions.total_pixels();
    let blocks = pixels / binary::PIXELS_PER_BLOCK;
    let vector_pixels = blocks * binary::PIXELS_PER_BLOCK;
    let mut output =
        CheckedDims::new_allow_empty(source.width(), source.height(), 1)?.try_alloc_buffer()?;
    if blocks != 0 {
        let factors = crate::color::hsv_factors();
        if factors.len() != 256 * 256 {
            return Err(PilError::InternalError(
                "HSV-to-One AVX-512F factor table has an invalid extent".into(),
            ));
        }
        // SAFETY: exact three-byte storage and full blocks are validated above;
        // lane 15 is masked for packed input and every factor index is byte-bounded.
        unsafe { threshold_blocks(source.as_raw(), factors, &mut output, blocks) };
    }
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.as_raw()[vector_pixels * 3..].chunks_exact(3))
    {
        let rgb = crate::color::hsv_pixel_to_rgb(pixel[0], pixel[1], pixel[2]);
        *destination = binary::threshold_rgb_triplet(&rgb);
    }
    binary::record_execution(blocks, blocks + pixels - vector_pixels);
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("HSV-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Converts the first fifteen packed HSV pixels in each block to RGB lanes.
///
/// # Safety
/// AVX-512F must be available. Every `byte_offset` must address a complete
/// 48-byte HSV block in `source`, and `factors` must contain 65,536 entries.
#[target_feature(enable = "avx512f")]
pub(super) unsafe fn hsv_rgb_lanes(
    source: &[u8],
    factors: &[[f32; 3]],
    byte_offset: usize,
) -> (arch::__m512i, arch::__m512i, arch::__m512i) {
    let offsets =
        arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    let active_lanes = 0x7fff;
    // The table is a contiguous allocation of 3-float array elements.
    let factor_table = factors.as_ptr().cast::<f32>();
    let half = arch::_mm512_set1_ps(0.5);
    // SAFETY: the caller guarantees a full 48-byte block. Mask lane 15 so the
    // packed gather reads offsets 0, 3, ..., 42 only; all table indexes stay in
    // 0..196608 because H, S, and V are bytes and the factor table is exact.
    unsafe {
        let base = source.as_ptr().add(byte_offset).cast::<i32>();
        let packed = arch::_mm512_mask_i32gather_epi32(
            arch::_mm512_setzero_si512(),
            active_lanes,
            offsets,
            base,
            1,
        );
        let hue = arch::_mm512_and_si512(packed, byte_mask);
        let saturation = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
        let value = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
        let factor_index = arch::_mm512_mullo_epi32(
            arch::_mm512_add_epi32(arch::_mm512_slli_epi32::<8>(hue), saturation),
            arch::_mm512_set1_epi32(3),
        );
        let red_factor = arch::_mm512_i32gather_ps(factor_index, factor_table, 4);
        let green_factor = arch::_mm512_i32gather_ps(
            arch::_mm512_add_epi32(factor_index, arch::_mm512_set1_epi32(1)),
            factor_table,
            4,
        );
        let blue_factor = arch::_mm512_i32gather_ps(
            arch::_mm512_add_epi32(factor_index, arch::_mm512_set1_epi32(2)),
            factor_table,
            4,
        );
        let value = arch::_mm512_cvtepi32_ps(value);
        (
            rounded_channel(value, red_factor, half),
            rounded_channel(value, green_factor, half),
            rounded_channel(value, blue_factor, half),
        )
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Thresholds the gathered RGB lanes and handles each block's last pixel scalarly.
///
/// # Safety
/// AVX-512F must be available. `source`, `factors`, and `output` must contain
/// at least `blocks * 48`, 65,536 entries, and `blocks * 16` elements.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_blocks(source: &[u8], factors: &[[f32; 3]], output: &mut [u8], blocks: usize) {
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let cutoff = arch::_mm512_set1_epi32(127_999);
    for block in 0..blocks {
        let pixel_offset = block * binary::PIXELS_PER_BLOCK;
        let byte_offset = pixel_offset * 3;
        // SAFETY: the caller validated complete source/output blocks, the
        // factor-table extent, and AVX-512F availability.
        unsafe {
            let (red, green, blue) = hsv_rgb_lanes(source, factors, byte_offset);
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
        let rgb = crate::color::hsv_pixel_to_rgb(last_pixel[0], last_pixel[1], last_pixel[2]);
        output[pixel_offset + 15] = binary::threshold_rgb_triplet(&rgb);
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Applies HSV scalar rounding to sixteen vector lanes.
///
/// # Safety
/// AVX-512F must be available. `value` lanes must be finite values in
/// `0..=255`, `factor` lanes must be in `0..=1`, and `half` lanes must equal
/// `0.5`.
#[target_feature(enable = "avx512f")]
unsafe fn rounded_channel(
    value: arch::__m512,
    factor: arch::__m512,
    half: arch::__m512,
) -> arch::__m512i {
    // HSV values are in 0..=255 and factor-table entries are in 0..=1, so the
    // product is finite and nonnegative. Comparing its exact fractional part
    // implements f32::round's half-away rule without letting `product + 0.5`
    // round a value immediately below a half up across an exponent boundary.
    // SAFETY: the caller enters this helper only from the AVX-512F block leaf.
    {
        let product = arch::_mm512_mul_ps(value, factor);
        let truncated = arch::_mm512_cvttps_epi32(product);
        let fraction = arch::_mm512_sub_ps(product, arch::_mm512_cvtepi32_ps(truncated));
        let round_up = arch::_mm512_cmp_ps_mask(fraction, half, arch::_CMP_GE_OQ);
        arch::_mm512_add_epi32(truncated, arch::_mm512_maskz_set1_epi32(round_up, 1))
    }
}
