//! Shared AVX-512F kernels and output packing for exact-mode Convert-to-One leaves.

#![allow(unsafe_code)] // Calls are reachable only from selected AVX-512F mode strategies.

use crate::compute::registry::support::{Backend, OperationId, PaletteInput, StrategySelection};
use crate::compute::{Architecture, registry::support::StrategyGuard};
use crate::error::PilError;
use crate::raster::{
    DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, Luma, Mode, RgbImage, RgbaImage,
};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

pub(crate) mod high_depth;

pub(crate) const PIXELS_PER_BLOCK: usize = 16;

type Luma16Image = ImageBuffer<Luma<u16>, Vec<u16>>;

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
const fn alpha_reciprocals() -> [i32; 256] {
    let mut reciprocals = [0; 256];
    let mut alpha = 1usize;
    while alpha < reciprocals.len() {
        reciprocals[alpha] = (65_536 / alpha) as i32;
        alpha += 1;
    }
    reciprocals
}

// Precomputed once: RGBa blocks share the table across all channels and calls.
static ALPHA_RECIPROCALS: [i32; 256] = alpha_reciprocals();

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_palette8_binary(
    source: &GrayImage,
    palette: PaletteInput<'_>,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    execute_palette_binary::<1>(
        source.width(),
        source.height(),
        source.as_raw(),
        palette,
        selection,
        Mode::ImagePalette8,
    )
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_palette_alpha8_binary(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    execute_palette_binary::<2>(
        source.width(),
        source.height(),
        source.as_raw(),
        palette,
        selection,
        Mode::ImagePaletteAlpha8,
    )
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn execute_palette_binary<const BYTES_PER_PIXEL: usize>(
    width: u32,
    height: u32,
    source: &[u8],
    palette: PaletteInput<'_>,
    selection: StrategySelection,
    source_mode: Mode,
) -> Result<DynamicImage, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(width, height, BYTES_PER_PIXEL as u8)?;
    if source.len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "palette-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    validate_selection(&selection, source_mode, BYTES_PER_PIXEL as u8)?;
    let pixels = dimensions.total_pixels();
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let mut threshold_by_index = [0i32; 256];
    for (index, threshold) in threshold_by_index.iter_mut().enumerate() {
        let [red, green, blue] =
            crate::compute::pool_cpu::helpers::palette::color(index as u8, palette);
        let luminance = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
        *threshold = if luminance >= 128_000 { 255 } else { 0 };
    }

    let output_dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, 1)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: selection validates AVX-512F and the loop reads complete source
    // blocks and writes the matching sixteen-byte output blocks.
    unsafe {
        threshold_palette_blocks::<BYTES_PER_PIXEL>(
            source.as_ptr(),
            threshold_by_index.as_ptr(),
            output.as_mut_ptr(),
            vector_pixels,
        )
    };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.chunks_exact(BYTES_PER_PIXEL).skip(vector_pixels))
    {
        let [red, green, blue] =
            crate::compute::pool_cpu::helpers::palette::color(pixel[0], palette);
        let luminance = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
        *destination = if luminance >= 128_000 { u8::MAX } else { 0 };
    }
    record_execution(vector_pixels / PIXELS_PER_BLOCK, pixels - vector_pixels);
    GrayImage::from_raw(width, height, output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("palette-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn validate_selection(
    selection: &StrategySelection,
    source_mode: Mode,
    source_bytes_per_pixel: u8,
) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != source_mode
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertBinaryAvx512F {
                source_bytes_per_pixel,
            })
    {
        return Err(PilError::InternalError(
            "Convert-to-One received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// Pillow converts I;16 variants through L before `1`: each endian-specific
// I;16-to-L path maps values above 255 to 255, then L-to-1 uses >= 128.
// Applying `sample > 127` to native u16 values preserves that result without
// constructing the intermediate L raster. See Pillow 13.0 Convert.c lines
// 97-101 and 763-784, and Image.py lines 1132-1147.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_i16_binary(
    source: &Luma16Image,
    selection: StrategySelection,
    source_mode: Mode,
) -> Result<DynamicImage, PilError> {
    let dims =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let pixels = dims.total_pixels();
    if source.as_raw().len() != pixels {
        return Err(PilError::InternalError(
            "I;16-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    validate_selection(&selection, source_mode, 2)?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: selection validates the exact I;16 owner and the block loop stays in bounds.
    unsafe { threshold_u16_blocks(source.as_raw(), &mut output, vector_pixels) };
    for (destination, &sample) in output[vector_pixels..]
        .iter_mut()
        .zip(&source.as_raw()[vector_pixels..])
    {
        *destination = if sample >= 128 { u8::MAX } else { 0 };
    }
    record_execution(vector_pixels / PIXELS_PER_BLOCK, pixels - vector_pixels);
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("I;16-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_rgba_binary(
    source: &RgbaImage,
    selection: StrategySelection,
    source_mode: Mode,
) -> Result<DynamicImage, PilError> {
    let dims =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = dims.total_pixels();
    if source.as_raw().len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "four-byte RGB-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    validate_selection(&selection, source_mode, 4)?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: the exact four-byte RGB layout and full 16-pixel blocks were validated.
    unsafe { threshold_rgba_rgb_blocks(source.as_raw(), &mut output, vector_pixels) };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.as_raw()[vector_pixels * 4..].chunks_exact(4))
    {
        let luminance =
            299 * i32::from(pixel[0]) + 587 * i32::from(pixel[1]) + 114 * i32::from(pixel[2]);
        *destination = if luminance >= 128_000 { u8::MAX } else { 0 };
    }
    record_execution(vector_pixels / PIXELS_PER_BLOCK, pixels - vector_pixels);
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("four-byte RGB-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_rgb24_binary(
    source: &RgbImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGB-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    validate_selection(&selection, Mode::ImageRgb8, 3)?;
    let pixels = dimensions.total_pixels();
    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: selection validates exact RGB storage; each full block has 48
    // source bytes and sixteen writable output bytes.
    unsafe { threshold_rgb24_blocks(source.as_raw(), &mut output, blocks) };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.as_raw()[vector_pixels * 3..].chunks_exact(3))
    {
        *destination = threshold_rgb_triplet(pixel);
    }
    record_execution(blocks, blocks + pixels - vector_pixels);
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("RGB-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_rgb_premultiplied_binary(
    source: &RgbaImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGBa-to-One AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    validate_selection(&selection, Mode::ImageRgbPremultiplied8, 4)?;
    let pixels = dimensions.total_pixels();
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let output_dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let mut output = output_dimensions.try_alloc_buffer()?;
    // SAFETY: selection validates the exact RGBa owner and every vector block
    // reads sixteen complete pixels and writes sixteen output bytes.
    unsafe { threshold_rgb_premultiplied_blocks(source.as_raw(), &mut output, vector_pixels) };
    for (destination, pixel) in output[vector_pixels..]
        .iter_mut()
        .zip(source.pixels().skip(vector_pixels))
    {
        let [red, green, blue] = [
            crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte(
                pixel[0], pixel[3],
            ),
            crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte(
                pixel[1], pixel[3],
            ),
            crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte(
                pixel[2], pixel[3],
            ),
        ];
        let luminance = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
        *destination = if luminance >= 128_000 { u8::MAX } else { 0 };
    }
    record_execution(vector_pixels / PIXELS_PER_BLOCK, pixels - vector_pixels);
    GrayImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::One)
        .ok_or_else(|| PilError::InternalError("RGBa-to-One output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_u16_blocks(source: &[u16], output: &mut [u8], pixels: usize) {
    // Zero-extended lanes compare strictly above 127, equivalent to >=128.
    let cutoff = arch::_mm512_set1_epi32(127);
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration reads sixteen u16 samples and writes sixteen output bytes.
        unsafe {
            let samples = arch::_mm256_loadu_si256(source.as_ptr().add(offset).cast());
            let widened = arch::_mm512_cvtepu16_epi32(samples);
            let mask = arch::_mm512_cmpgt_epi32_mask(widened, cutoff);
            store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn threshold_rgba_rgb_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let mask_byte = arch::_mm512_set1_epi32(0xff);
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let cutoff = arch::_mm512_set1_epi32(127_999);
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each block reads sixteen packed RGBA/RGBX dwords and writes sixteen bytes.
        unsafe {
            let packed = arch::_mm512_loadu_si512(source.as_ptr().add(offset * 4).cast());
            let red = arch::_mm512_and_si512(packed, mask_byte);
            let green = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), mask_byte);
            let blue = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), mask_byte);
            let red = arch::_mm512_mullo_epi32(red, red_weight);
            let green = arch::_mm512_mullo_epi32(green, green_weight);
            let blue = arch::_mm512_mullo_epi32(blue, blue_weight);
            let luminance = arch::_mm512_add_epi32(arch::_mm512_add_epi32(red, green), blue);
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
/// Gathers fifteen packed RGB triplets per block and thresholds the final pixel scalarly.
///
/// # Safety
/// AVX-512F must be available. Each block spans 48 valid source bytes and
/// sixteen writable outputs; only gather lanes zero through fourteen are active.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_rgb24_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    // `setr` preserves argument order from lane 0; active lanes read offsets 0, 3, ..., 42.
    let offsets =
        arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
    let active_lanes = 0x7fff;
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let cutoff = arch::_mm512_set1_epi32(127_999);
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        let byte_offset = pixel_offset * 3;
        // SAFETY: the mask disables lane 15, and each remaining 4-byte gather
        // starts at offsets 0..=42 inside this block's 48-byte source span.
        unsafe {
            let base = source.as_ptr().add(byte_offset).cast::<i32>();
            let packed = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                active_lanes,
                offsets,
                base,
                1,
            );
            let red = arch::_mm512_and_si512(packed, byte_mask);
            let green = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
            let blue = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
            let red = arch::_mm512_mullo_epi32(red, red_weight);
            let green = arch::_mm512_mullo_epi32(green, green_weight);
            let blue = arch::_mm512_mullo_epi32(blue, blue_weight);
            let luminance = arch::_mm512_add_epi32(arch::_mm512_add_epi32(red, green), blue);
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            store_binary_mask(output.as_mut_ptr().add(pixel_offset), mask);
        }
        output[pixel_offset + 15] =
            threshold_rgb_triplet(&source[byte_offset + 45..byte_offset + 48]);
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[inline]
pub(crate) fn threshold_rgb_triplet(pixel: &[u8]) -> u8 {
    let luminance =
        299 * i32::from(pixel[0]) + 587 * i32::from(pixel[1]) + 114 * i32::from(pixel[2]);
    if luminance >= 128_000 { u8::MAX } else { 0 }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
/// Gathers palette-index thresholds for sixteen P or PA pixels.
///
/// # Safety
/// AVX-512F must be available. The caller guarantees complete input blocks,
/// initialized 256-entry palette thresholds, and sixteen writable outputs.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_palette_blocks<const BYTES_PER_PIXEL: usize>(
    source: *const u8,
    thresholds: *const i32,
    output: *mut u8,
    pixels: usize,
) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: the caller bounds each iteration to sixteen complete pixels.
        unsafe {
            let indexes = if BYTES_PER_PIXEL == 1 {
                let bytes = arch::_mm_loadu_si128(source.add(offset).cast());
                arch::_mm512_cvtepu8_epi32(bytes)
            } else {
                let words = arch::_mm256_loadu_si256(source.add(offset * 2).cast());
                let lanes = arch::_mm512_cvtepu16_epi32(words);
                arch::_mm512_and_si512(lanes, arch::_mm512_set1_epi32(0xff))
            };
            let gathered = arch::_mm512_i32gather_epi32(indexes, thresholds, 4);
            let mask = arch::_mm512_cmpgt_epi32_mask(gathered, arch::_mm512_setzero_si512());
            store_binary_mask(output.add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
/// Unpremultiplies each RGBa sample and thresholds its straight RGB lanes.
///
/// # Safety
/// AVX-512F must be available. `pixels` is a multiple of sixteen and bounded
/// by complete source pixels and writable output lanes.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_rgb_premultiplied_blocks(source: &[u8], output: &mut [u8], pixels: usize) {
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let cutoff = arch::_mm512_set1_epi32(127_999);
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration reads 64 RGBa bytes and writes sixteen bytes.
        unsafe {
            let packed = arch::_mm512_loadu_si512(source.as_ptr().add(offset * 4).cast());
            let alpha = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 24), byte_mask);
            let reciprocals = arch::_mm512_i32gather_epi32(alpha, ALPHA_RECIPROCALS.as_ptr(), 4);
            let red = unpremultiply_rgb_lane(
                arch::_mm512_and_si512(packed, byte_mask),
                alpha,
                reciprocals,
            );
            let green = unpremultiply_rgb_lane(
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask),
                alpha,
                reciprocals,
            );
            let blue = unpremultiply_rgb_lane(
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask),
                alpha,
                reciprocals,
            );
            let red = arch::_mm512_mullo_epi32(red, red_weight);
            let green = arch::_mm512_mullo_epi32(green, green_weight);
            let blue = arch::_mm512_mullo_epi32(blue, blue_weight);
            let luminance = arch::_mm512_add_epi32(arch::_mm512_add_epi32(red, green), blue);
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
/// Applies Pillow's exact floor unpremultiplication to sixteen byte lanes.
///
/// # Safety
/// AVX-512F must be available; all vector inputs contain sixteen nonnegative
/// byte values widened to dwords, with reciprocal entries gathered by alpha.
#[target_feature(enable = "avx512f")]
unsafe fn unpremultiply_rgb_lane(
    value: arch::__m512i,
    alpha: arch::__m512i,
    reciprocal: arch::__m512i,
) -> arch::__m512i {
    // SAFETY: this function is entered only from the AVX-512F block kernel.
    unsafe {
        let numerator = arch::_mm512_mullo_epi32(value, arch::_mm512_set1_epi32(255));
        // `numerator * floor(65536 / alpha)` is at most 65025 * 65536, which
        // fits in an unsigned dword; logical shift gives the quotient estimate.
        let estimate = arch::_mm512_srli_epi32(arch::_mm512_mullo_epi32(numerator, reciprocal), 16);
        // Reciprocal truncation leaves the estimate exact or one low. Test
        // the next quotient directly, then retain raw color for alpha 0/255.
        let next = arch::_mm512_mullo_epi32(
            arch::_mm512_add_epi32(estimate, arch::_mm512_set1_epi32(1)),
            alpha,
        );
        let too_large = arch::_mm512_cmpgt_epi32_mask(next, numerator);
        let zero_alpha = arch::_mm512_cmpeq_epi32_mask(alpha, arch::_mm512_setzero_si512());
        let correction = !too_large & !zero_alpha;
        let corrected =
            arch::_mm512_add_epi32(estimate, arch::_mm512_maskz_set1_epi32(correction, 1));
        let bounded = arch::_mm512_min_epu32(corrected, arch::_mm512_set1_epi32(255));
        let full_alpha = arch::_mm512_cmpeq_epi32_mask(alpha, arch::_mm512_set1_epi32(255));
        arch::_mm512_mask_blend_epi32(full_alpha | zero_alpha, bounded, value)
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
/// Stores sixteen expanded bilevel samples from the corresponding lane mask.
///
/// # Safety
/// AVX-512F must be available and `destination` must point to sixteen writable bytes.
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn store_binary_mask(destination: *mut u8, mask: u16) {
    // SAFETY: the target feature is declared above and the caller guarantees sixteen output bytes.
    unsafe {
        let lanes = arch::_mm512_maskz_set1_epi32(mask, -1);
        let bytes = arch::_mm512_cvtepi32_epi8(lanes);
        arch::_mm_storeu_si128(destination.cast(), bytes);
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn record_execution(vector_blocks: usize, scalar_pixels: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_pixels as u64);
}
