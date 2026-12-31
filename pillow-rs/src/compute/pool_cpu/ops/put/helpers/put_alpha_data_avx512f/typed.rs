#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use super::{
    BYTE_GROUP, RGBA16_GROUP, RGBA32F_GROUP, checked_layout, record_execution, require_avx512f,
};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::put::helpers::{
    alpha_mask::normalize_sample,
    put_alpha::{alpha_u8_to_f32, alpha_u8_to_u16},
    put_alpha_data::AlphaDataInput,
};
use crate::error::PilError;
use crate::raster::{ImageBuffer, Luma, LumaA, Rgb, Rgb32FImage, Rgba, Rgba32FImage};

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn luma16_to_la16(
    input: AlphaDataInput<'_, Luma<u16>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 2)?;
    input.mask.with_samples(
        |mask| luma16_to_la16_samples::<true>(input.image, mask, dimensions),
        |mask| luma16_to_la16_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn luma16_to_la16_samples<const MASK_ONE: bool>(
    image: &ImageBuffer<Luma<u16>, Vec<u16>>,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    let samples = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates exactly one native u16 source sample
    // and one mask byte per pixel; each block emits 16 LA16 pixels.
    unsafe {
        luma16_to_la16_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            samples.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        samples[pixel * 2] = image.as_raw()[pixel];
        samples[pixel * 2 + 1] = alpha_u8_to_u16(normalize_sample::<MASK_ONE>(mask[pixel]));
    }
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn replace_la16(
    input: AlphaDataInput<'_, LumaA<u16>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 4)?;
    input.mask.with_samples(
        |mask| replace_la16_samples::<true>(input.image, mask, dimensions),
        |mask| replace_la16_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn replace_la16_samples<const MASK_ONE: bool>(
    image: &ImageBuffer<LumaA<u16>, Vec<u16>>,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    let samples = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates 16 complete LA16 pixels per vector
    // block and the matching mask bytes.
    unsafe {
        replace_la16_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            samples.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        samples[pixel * 2] = image.as_raw()[pixel * 2];
        samples[pixel * 2 + 1] = alpha_u8_to_u16(normalize_sample::<MASK_ONE>(mask[pixel]));
    }
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn rgb16_to_rgba16(
    input: AlphaDataInput<'_, Rgb<u16>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 6)?;
    input.mask.with_samples(
        |mask| rgb16_to_rgba16_samples::<true>(input.image, mask, dimensions),
        |mask| rgb16_to_rgba16_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn rgb16_to_rgba16_samples<const MASK_ONE: bool>(
    image: &ImageBuffer<Rgb<u16>, Vec<u16>>,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    let samples = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates complete 16-pixel RGB16 groups;
    // the final blue gather lane is masked and copied by the scalar tail.
    unsafe {
        rgb16_to_rgba16_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            samples.as_mut_ptr(),
            full_pixels,
        );
    }
    for block in (BYTE_GROUP - 1..full_pixels).step_by(BYTE_GROUP) {
        samples[block * 4 + 2] = image.as_raw()[block * 3 + 2];
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let source = &image.as_raw()[pixel * 3..pixel * 3 + 3];
        let output = &mut samples[pixel * 4..pixel * 4 + 4];
        output[..3].copy_from_slice(source);
        output[3] = alpha_u8_to_u16(normalize_sample::<MASK_ONE>(mask[pixel]));
    }
    let blocks = full_pixels / BYTE_GROUP;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn replace_rgba16(
    input: AlphaDataInput<'_, Rgba<u16>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 8)?;
    input.mask.with_samples(
        |mask| replace_rgba16_samples::<true>(input.image, mask, dimensions),
        |mask| replace_rgba16_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn replace_rgba16_samples<const MASK_ONE: bool>(
    image: &ImageBuffer<Rgba<u16>, Vec<u16>>,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    let samples = output.as_mut();
    let full_pixels = dimensions.total_pixels() / RGBA16_GROUP * RGBA16_GROUP;
    // SAFETY: checked_layout validates eight RGBA16 pixels and mask samples
    // per vector block; the remaining pixels use the scalar loop.
    unsafe {
        replace_rgba16_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            samples.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        samples[pixel * 4..pixel * 4 + 3]
            .copy_from_slice(&image.as_raw()[pixel * 4..pixel * 4 + 3]);
        samples[pixel * 4 + 3] = alpha_u8_to_u16(normalize_sample::<MASK_ONE>(mask[pixel]));
    }
    record_execution(
        full_pixels / RGBA16_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn rgb32f_to_rgba32f(
    input: AlphaDataInput<'_, Rgb<f32>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Rgba32FImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 12)?;
    input.mask.with_samples(
        |mask| rgb32f_to_rgba32f_samples::<true>(input.image, mask, dimensions),
        |mask| rgb32f_to_rgba32f_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn rgb32f_to_rgba32f_samples<const MASK_ONE: bool>(
    image: &Rgb32FImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<Rgba32FImage, PilError> {
    let mut output = Rgba32FImage::try_new(image.width(), image.height())?;
    let samples = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates 48 RGB32F source samples, 16 masks,
    // and 64 output samples for each complete block.
    unsafe {
        rgb32f_to_rgba32f_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            samples.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let source = &image.as_raw()[pixel * 3..pixel * 3 + 3];
        let output = &mut samples[pixel * 4..pixel * 4 + 4];
        output[..3].copy_from_slice(source);
        output[3] = alpha_u8_to_f32(normalize_sample::<MASK_ONE>(mask[pixel]));
    }
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn replace_rgba32f(
    input: AlphaDataInput<'_, Rgba<f32>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Rgba32FImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 16)?;
    input.mask.with_samples(
        |mask| replace_rgba32f_samples::<true>(input.image, mask, dimensions),
        |mask| replace_rgba32f_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn replace_rgba32f_samples<const MASK_ONE: bool>(
    image: &Rgba32FImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<Rgba32FImage, PilError> {
    let mut output = Rgba32FImage::try_new(image.width(), image.height())?;
    let samples = output.as_mut();
    let full_pixels = dimensions.total_pixels() / RGBA32F_GROUP * RGBA32F_GROUP;
    // SAFETY: checked_layout validates four RGBA32F pixels and four mask
    // samples per vector block; the tail is handled scalarly.
    unsafe {
        replace_rgba32f_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            samples.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        samples[pixel * 4..pixel * 4 + 3]
            .copy_from_slice(&image.as_raw()[pixel * 4..pixel * 4 + 3]);
        samples[pixel * 4 + 3] = alpha_u8_to_f32(normalize_sample::<MASK_ONE>(mask[pixel]));
    }
    record_execution(
        full_pixels / RGBA32F_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn luma16_to_la16_blocks<const MASK_ONE: bool>(
    source: *const u16,
    mask: *const u8,
    output: *mut u16,
    pixels: usize,
) {
    // SAFETY: each block reads 16 u16 samples and 16 mask bytes, then writes
    // 16 complete interleaved LA16 pixels.
    unsafe {
        let one = arch::_mm512_set1_epi32(1);
        let scale = arch::_mm512_set1_epi32(257);
        let shift = arch::_mm512_set1_epi32(16);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let luma = arch::_mm256_loadu_si256(source.add(pixel).cast());
            let luma = arch::_mm512_cvtepu16_epi32(luma);
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_min_epu32(alpha, one);
                alpha = arch::_mm512_mullo_epi32(alpha, arch::_mm512_set1_epi32(255));
            }
            let alpha = arch::_mm512_mullo_epi32(alpha, scale);
            let values = arch::_mm512_or_si512(luma, arch::_mm512_sllv_epi32(alpha, shift));
            arch::_mm512_storeu_si512(output.add(pixel * 2).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_la16_blocks<const MASK_ONE: bool>(
    source: *const u16,
    mask: *const u8,
    output: *mut u16,
    pixels: usize,
) {
    // SAFETY: each block covers 16 LA16 pixels and the matching 16 mask bytes.
    unsafe {
        let luma_mask = arch::_mm512_set1_epi32(0x0000_ffff);
        let one = arch::_mm512_set1_epi32(1);
        let scale = arch::_mm512_set1_epi32(257);
        let shift = arch::_mm512_set1_epi32(16);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let source = arch::_mm512_loadu_si512(source.add(pixel * 2).cast());
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_min_epu32(alpha, one);
                alpha = arch::_mm512_mullo_epi32(alpha, arch::_mm512_set1_epi32(255));
            }
            let alpha = arch::_mm512_mullo_epi32(alpha, scale);
            let values = arch::_mm512_or_si512(
                arch::_mm512_and_si512(source, luma_mask),
                arch::_mm512_sllv_epi32(alpha, shift),
            );
            arch::_mm512_storeu_si512(output.add(pixel * 2).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn rgb16_to_rgba16_blocks<const MASK_ONE: bool>(
    source: *const u16,
    mask: *const u8,
    output: *mut u16,
    pixels: usize,
) {
    // SAFETY: red/green gathers and blue lanes 0..14 remain in each 96-byte
    // RGB16 group; blue lane 15 is masked. Both scatters fit the 128-byte
    // RGBA16 output group. The caller writes lane 15's blue sample scalarly.
    unsafe {
        let red_indices =
            arch::_mm512_set_epi32(90, 84, 78, 72, 66, 60, 54, 48, 42, 36, 30, 24, 18, 12, 6, 0);
        let green_indices =
            arch::_mm512_set_epi32(92, 86, 80, 74, 68, 62, 56, 50, 44, 38, 32, 26, 20, 14, 8, 2);
        let blue_indices = arch::_mm512_set_epi32(
            94, 88, 82, 76, 70, 64, 58, 52, 46, 40, 34, 28, 22, 16, 10, 4,
        );
        let output_rg_indices = arch::_mm512_set_epi32(
            120, 112, 104, 96, 88, 80, 72, 64, 56, 48, 40, 32, 24, 16, 8, 0,
        );
        let output_ba_indices = arch::_mm512_set_epi32(
            124, 116, 108, 100, 92, 84, 76, 68, 60, 52, 44, 36, 28, 20, 12, 4,
        );
        let sample_mask = arch::_mm512_set1_epi32(0x0000_ffff);
        let one = arch::_mm512_set1_epi32(1);
        let scale = arch::_mm512_set1_epi32(257);
        let shift = arch::_mm512_set1_epi32(16);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let input = source.add(pixel * 3).cast::<u8>().cast();
            let red = arch::_mm512_i32gather_epi32(red_indices, input, 1);
            let green = arch::_mm512_i32gather_epi32(green_indices, input, 1);
            let blue = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                blue_indices,
                input,
                1,
            );
            let red = arch::_mm512_and_si512(red, sample_mask);
            let green = arch::_mm512_slli_epi32(arch::_mm512_and_si512(green, sample_mask), 16);
            let blue = arch::_mm512_and_si512(blue, sample_mask);
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_min_epu32(alpha, one);
                alpha = arch::_mm512_mullo_epi32(alpha, arch::_mm512_set1_epi32(255));
            }
            let alpha = arch::_mm512_sllv_epi32(arch::_mm512_mullo_epi32(alpha, scale), shift);
            let output = output.add(pixel * 4).cast::<u8>().cast();
            arch::_mm512_i32scatter_epi32(
                output,
                output_rg_indices,
                arch::_mm512_or_si512(red, green),
                1,
            );
            arch::_mm512_i32scatter_epi32(
                output,
                output_ba_indices,
                arch::_mm512_or_si512(blue, alpha),
                1,
            );
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_rgba16_blocks<const MASK_ONE: bool>(
    source: *const u16,
    mask: *const u8,
    output: *mut u16,
    pixels: usize,
) {
    // SAFETY: each block reads/writes eight RGBA16 pixels and eight mask
    // samples; AVX-512F expand places those samples in the alpha dword lanes.
    unsafe {
        let alpha_dwords = arch::_mm512_set1_epi32(0x0000_ffff);
        let one = arch::_mm512_set1_epi32(1);
        let scale = arch::_mm512_set1_epi32(257);
        for pixel in (0..pixels).step_by(RGBA16_GROUP) {
            let mask_bytes = arch::_mm_loadl_epi64(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_min_epu32(alpha, one);
                alpha = arch::_mm512_mullo_epi32(alpha, arch::_mm512_set1_epi32(255));
            }
            alpha = arch::_mm512_mullo_epi32(alpha, scale);
            let alpha = arch::_mm512_maskz_expand_epi32(0xaaaa, alpha);
            let alpha = arch::_mm512_slli_epi32(alpha, 16);
            let source = arch::_mm512_loadu_si512(source.add(pixel * 4).cast());
            let low_samples = arch::_mm512_and_si512(source, alpha_dwords);
            let values = arch::_mm512_or_si512(
                arch::_mm512_mask_blend_epi32(0xaaaa, source, low_samples),
                alpha,
            );
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn rgb32f_to_rgba32f_blocks<const MASK_ONE: bool>(
    source: *const f32,
    mask: *const u8,
    output: *mut f32,
    pixels: usize,
) {
    // SAFETY: channel gather indices address 48 floats per 16-pixel RGB
    // block and scatter indices address 64 output floats; mask has 16 bytes.
    unsafe {
        let red_indices =
            arch::_mm512_set_epi32(45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3, 0);
        let green_indices =
            arch::_mm512_set_epi32(46, 43, 40, 37, 34, 31, 28, 25, 22, 19, 16, 13, 10, 7, 4, 1);
        let blue_indices =
            arch::_mm512_set_epi32(47, 44, 41, 38, 35, 32, 29, 26, 23, 20, 17, 14, 11, 8, 5, 2);
        let red_output =
            arch::_mm512_set_epi32(60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4, 0);
        let green_output =
            arch::_mm512_set_epi32(61, 57, 53, 49, 45, 41, 37, 33, 29, 25, 21, 17, 13, 9, 5, 1);
        let blue_output =
            arch::_mm512_set_epi32(62, 58, 54, 50, 46, 42, 38, 34, 30, 26, 22, 18, 14, 10, 6, 2);
        let alpha_output =
            arch::_mm512_set_epi32(63, 59, 55, 51, 47, 43, 39, 35, 31, 27, 23, 19, 15, 11, 7, 3);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(255);
        let divisor = arch::_mm512_set1_ps(255.0);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let input = source.add(pixel * 3);
            let red = arch::_mm512_i32gather_ps(red_indices, input, 4);
            let green = arch::_mm512_i32gather_ps(green_indices, input, 4);
            let blue = arch::_mm512_i32gather_ps(blue_indices, input, 4);
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, one), maximum);
            }
            let alpha = arch::_mm512_div_ps(arch::_mm512_cvtepi32_ps(alpha), divisor);
            let output = output.add(pixel * 4);
            arch::_mm512_i32scatter_ps(output, red_output, red, 4);
            arch::_mm512_i32scatter_ps(output, green_output, green, 4);
            arch::_mm512_i32scatter_ps(output, blue_output, blue, 4);
            arch::_mm512_i32scatter_ps(output, alpha_output, alpha, 4);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_rgba32f_blocks<const MASK_ONE: bool>(
    source: *const f32,
    mask: *const u8,
    output: *mut f32,
    pixels: usize,
) {
    // SAFETY: each group contains four RGBA32F pixels and four mask bytes;
    // source loads, output stores, and masked alpha scatters stay in bounds.
    unsafe {
        let alpha_indices =
            arch::_mm512_set_epi32(63, 59, 55, 51, 47, 43, 39, 35, 31, 27, 23, 19, 15, 11, 7, 3);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(255);
        let divisor = arch::_mm512_set1_ps(255.0);
        for pixel in (0..pixels).step_by(RGBA32F_GROUP) {
            let source_values = arch::_mm512_loadu_ps(source.add(pixel * 4));
            arch::_mm512_storeu_ps(output.add(pixel * 4), source_values);
            let mask_word = core::ptr::read_unaligned(mask.add(pixel).cast::<i32>());
            let mask_bytes = arch::_mm_cvtsi32_si128(mask_word);
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, one), maximum);
            }
            let alpha = arch::_mm512_div_ps(arch::_mm512_cvtepi32_ps(alpha), divisor);
            arch::_mm512_mask_i32scatter_ps(output.add(pixel * 4), 0x000f, alpha_indices, alpha, 4);
        }
    }
}
