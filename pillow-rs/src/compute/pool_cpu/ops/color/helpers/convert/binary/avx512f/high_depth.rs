//! AVX-512F Convert-to-One kernels for internal typed high-depth modes.

#![allow(unsafe_code)] // Reached only from exact mode-owned AVX-512F strategies.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::HighDepthPixel;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, ImageBuffer, LumaA, Mode, Rgb, Rgba};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

type LumaA16Image = ImageBuffer<LumaA<u16>, Vec<u16>>;
type Rgb16Image = ImageBuffer<Rgb<u16>, Vec<u16>>;
type Rgba16Image = ImageBuffer<Rgba<u16>, Vec<u16>>;
type Rgb32FImage = ImageBuffer<Rgb<f32>, Vec<f32>>;
type Rgba32FImage = ImageBuffer<Rgba<f32>, Vec<f32>>;

const BLOCK_PIXELS: usize = binary::PIXELS_PER_BLOCK;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn one_buffer(width: u32, height: u32) -> Result<Vec<u8>, PilError> {
    CheckedDims::new_allow_empty(width, height, 1)?.try_alloc_buffer()
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_luma_a16(
    source: &LumaA16Image,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = checked_extent(
        source.width(),
        source.height(),
        4,
        2,
        source.as_raw().len(),
        Mode::ImageLumaA16,
        &selection,
    )?;
    let pixels = dims.total_pixels();
    let vector_pixels = pixels / BLOCK_PIXELS * BLOCK_PIXELS;
    let mut output = one_buffer(source.width(), source.height())?;
    if vector_pixels != 0 {
        // SAFETY: dimensions validate exact LA16 storage and complete 16-pixel blocks.
        unsafe { threshold_luma_a16_blocks(source.as_raw().as_ptr(), &mut output, vector_pixels) };
    }
    fill_scalar_tail(
        &mut output,
        vector_pixels,
        source
            .pixels()
            .skip(vector_pixels)
            .map(|pixel| pixel.0[0] >= 32_768),
    );
    finish_output(
        source.width(),
        source.height(),
        output,
        vector_pixels,
        pixels,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_rgb16(
    source: &Rgb16Image,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = checked_extent(
        source.width(),
        source.height(),
        6,
        2,
        source.as_raw().len(),
        Mode::ImageRgb16,
        &selection,
    )?;
    let pixels = dims.total_pixels();
    let vector_pixels = pixels / BLOCK_PIXELS * BLOCK_PIXELS;
    let mut output = one_buffer(source.width(), source.height())?;
    if vector_pixels != 0 {
        // SAFETY: dimensions validate exact RGB16 storage and complete 16-pixel blocks.
        unsafe {
            threshold_u16_rgb_blocks::<3>(source.as_raw().as_ptr(), &mut output, vector_pixels)
        };
    }
    fill_scalar_tail(
        &mut output,
        vector_pixels,
        source
            .pixels()
            .skip(vector_pixels)
            .map(|pixel| rgb8_is_white(&pixel.rgb8().0)),
    );
    finish_output(
        source.width(),
        source.height(),
        output,
        vector_pixels,
        pixels,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_rgba16(
    source: &Rgba16Image,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = checked_extent(
        source.width(),
        source.height(),
        8,
        2,
        source.as_raw().len(),
        Mode::ImageRgba16,
        &selection,
    )?;
    let pixels = dims.total_pixels();
    let vector_pixels = pixels / BLOCK_PIXELS * BLOCK_PIXELS;
    let mut output = one_buffer(source.width(), source.height())?;
    if vector_pixels != 0 {
        // SAFETY: dimensions validate exact RGBA16 storage and complete 16-pixel blocks.
        unsafe {
            threshold_u16_rgb_blocks::<4>(source.as_raw().as_ptr(), &mut output, vector_pixels)
        };
    }
    fill_scalar_tail(
        &mut output,
        vector_pixels,
        source
            .pixels()
            .skip(vector_pixels)
            .map(|pixel| rgb8_is_white(&pixel.rgb8().0)),
    );
    finish_output(
        source.width(),
        source.height(),
        output,
        vector_pixels,
        pixels,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_rgb32f(
    source: &Rgb32FImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = checked_extent(
        source.width(),
        source.height(),
        12,
        4,
        source.as_raw().len(),
        Mode::ImageRgb32F,
        &selection,
    )?;
    let pixels = dims.total_pixels();
    let vector_pixels = pixels / BLOCK_PIXELS * BLOCK_PIXELS;
    let mut output = one_buffer(source.width(), source.height())?;
    if vector_pixels != 0 {
        // SAFETY: dimensions validate exact RGB32F storage and complete 16-pixel blocks.
        unsafe {
            threshold_f32_rgb_blocks::<3>(source.as_raw().as_ptr(), &mut output, vector_pixels)
        };
    }
    fill_scalar_tail(
        &mut output,
        vector_pixels,
        source
            .pixels()
            .skip(vector_pixels)
            .map(|pixel| rgb8_is_white(&pixel.rgb8().0)),
    );
    finish_output(
        source.width(),
        source.height(),
        output,
        vector_pixels,
        pixels,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_rgba32f(
    source: &Rgba32FImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dims = checked_extent(
        source.width(),
        source.height(),
        16,
        4,
        source.as_raw().len(),
        Mode::ImageRgba32F,
        &selection,
    )?;
    let pixels = dims.total_pixels();
    let vector_pixels = pixels / BLOCK_PIXELS * BLOCK_PIXELS;
    let mut output = one_buffer(source.width(), source.height())?;
    if vector_pixels != 0 {
        // SAFETY: dimensions validate exact RGBA32F storage and complete 16-pixel blocks.
        unsafe {
            threshold_f32_rgb_blocks::<4>(source.as_raw().as_ptr(), &mut output, vector_pixels)
        };
    }
    fill_scalar_tail(
        &mut output,
        vector_pixels,
        source
            .pixels()
            .skip(vector_pixels)
            .map(|pixel| rgb8_is_white(&pixel.rgb8().0)),
    );
    finish_output(
        source.width(),
        source.height(),
        output,
        vector_pixels,
        pixels,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn checked_extent(
    width: u32,
    height: u32,
    bytes_per_pixel: u8,
    sample_bytes: usize,
    source_samples: usize,
    source_mode: Mode,
    selection: &StrategySelection,
) -> Result<CheckedDims, PilError> {
    let dims = CheckedDims::new_allow_empty(width, height, bytes_per_pixel)?;
    if source_samples != dims.total_bytes() / sample_bytes {
        return Err(PilError::InternalError(
            "high-depth Convert-to-One source storage does not match its dimensions".into(),
        ));
    }
    binary::validate_selection(selection, source_mode, bytes_per_pixel)?;
    Ok(dims)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn fill_scalar_tail(output: &mut [u8], vector_pixels: usize, tail: impl Iterator<Item = bool>) {
    for (destination, white) in output[vector_pixels..].iter_mut().zip(tail) {
        *destination = if white { u8::MAX } else { 0 };
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn finish_output(
    width: u32,
    height: u32,
    output: Vec<u8>,
    vector_pixels: usize,
    pixels: usize,
) -> Result<DynamicImage, PilError> {
    binary::record_execution(vector_pixels / BLOCK_PIXELS, pixels - vector_pixels);
    GrayImage::from_raw(width, height, output)
        .map(DynamicImage::One)
        .ok_or_else(|| {
            PilError::InternalError("high-depth Convert-to-One output shape mismatch".into())
        })
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline(always)]
fn rgb8_is_white(rgb: &[u8]) -> bool {
    crate::color::grayscale_rgb_pixel(rgb, 0) >= 128
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Reads sixteen LA16 luma values and applies their exact RGB8 projection threshold.
///
/// # Safety
/// AVX-512F must be available; `source` contains complete 16-pixel LA16 blocks
/// and `output` has at least `pixels` writable bytes.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_luma_a16_blocks(source: *const u16, output: &mut [u8], pixels: usize) {
    // Default rounds u16 to u8 as `(sample + 128) / 257`, then thresholds at
    // 128; that is exactly the native-sample comparison `sample > 32767`.
    let cutoff = arch::_mm512_set1_epi32(32_767);
    for offset in (0..pixels).step_by(BLOCK_PIXELS) {
        // SAFETY: each block is exactly 16 interleaved pairs; low words are the luma samples.
        unsafe {
            let packed = arch::_mm512_loadu_si512(source.add(offset * 2).cast());
            let luma = arch::_mm512_and_si512(packed, arch::_mm512_set1_epi32(0xffff));
            let mask = arch::_mm512_cmpgt_epi32_mask(luma, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Projects typed interleaved u16 RGB(A) lanes to RGB8 before exact luma thresholding.
///
/// # Safety
/// AVX-512F must be available. `channels` is 3 or 4, `source` contains complete
/// blocks, and the output span contains `pixels` writable bytes.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_u16_rgb_blocks<const CHANNELS: i32>(
    source: *const u16,
    output: &mut [u8],
    pixels: usize,
) {
    let lanes = arch::_mm512_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
    let weights = [19_595, 38_470, 7_471].map(|weight| arch::_mm512_set1_epi32(weight));
    // Default thresholds the rounded RGB8 projection with zero Q16 bias:
    // sum >= 128 * 65536 is equivalent to comparing strictly above this value.
    let cutoff = arch::_mm512_set1_epi32(8_388_607);
    for offset in (0..pixels).step_by(BLOCK_PIXELS) {
        // SAFETY: each gather index addresses one of the 48 or 64 u16 source
        // samples in the complete interleaved block; the output block has 16 bytes.
        unsafe {
            let base = source.add(offset * CHANNELS as usize);
            let red = rounded_u8_from_u16(load_u16_channel(base, lanes, CHANNELS, 0));
            let green = rounded_u8_from_u16(load_u16_channel(base, lanes, CHANNELS, 1));
            let blue = rounded_u8_from_u16(load_u16_channel(base, lanes, CHANNELS, 2));
            let luminance = arch::_mm512_add_epi32(
                arch::_mm512_add_epi32(
                    arch::_mm512_mullo_epi32(red, weights[0]),
                    arch::_mm512_mullo_epi32(green, weights[1]),
                ),
                arch::_mm512_mullo_epi32(blue, weights[2]),
            );
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Gathers and widens one interleaved native u16 channel for a 16-pixel block.
///
/// # Safety
/// AVX-512F must be available; `channels` is 3 or 4 and every selected u16
/// sample belongs to a complete source block.
#[target_feature(enable = "avx512f")]
unsafe fn load_u16_channel(
    source: *const u16,
    lanes: arch::__m512i,
    channels: i32,
    channel: i32,
) -> arch::__m512i {
    let sample_indices = arch::_mm512_add_epi32(
        arch::_mm512_mullo_epi32(lanes, arch::_mm512_set1_epi32(channels)),
        arch::_mm512_set1_epi32(channel),
    );
    let dword_indices = arch::_mm512_srli_epi32::<1>(sample_indices);
    let shifts = arch::_mm512_slli_epi32::<4>(arch::_mm512_and_si512(
        sample_indices,
        arch::_mm512_set1_epi32(1),
    ));
    // SAFETY: callers bound each sample index to its block; paired-word gathers
    // stay within the complete interleaved block for channels 3 and 4.
    unsafe {
        let packed = arch::_mm512_i32gather_epi32(dword_indices, source.cast(), 4);
        arch::_mm512_and_si512(
            arch::_mm512_srlv_epi32(packed, shifts),
            arch::_mm512_set1_epi32(0xffff),
        )
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Applies the exact `FromPrimitive<u16> for u8` rounded scaling to sixteen lanes.
///
/// # Safety
/// AVX-512F must be available; each lane contains an unsigned 16-bit value widened to dword.
#[target_feature(enable = "avx512f")]
unsafe fn rounded_u8_from_u16(sample: arch::__m512i) -> arch::__m512i {
    let adjusted = arch::_mm512_add_epi32(sample, arch::_mm512_set1_epi32(128));
    let quotient = arch::_mm512_srli_epi32::<8>(adjusted);
    let remainder = arch::_mm512_and_si512(adjusted, arch::_mm512_set1_epi32(255));
    let correction = arch::_mm512_cmpgt_epi32_mask(quotient, remainder);
    arch::_mm512_sub_epi32(quotient, arch::_mm512_maskz_set1_epi32(correction, 1))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Converts interleaved f32 RGB(A) channels through the exact native RGB8 projection.
///
/// # Safety
/// AVX-512F must be available. `channels` is 3 or 4, `source` contains complete
/// blocks, and `output` contains `pixels` writable bytes.
#[target_feature(enable = "avx512f")]
unsafe fn threshold_f32_rgb_blocks<const CHANNELS: i32>(
    source: *const f32,
    output: &mut [u8],
    pixels: usize,
) {
    let lanes = arch::_mm512_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
    let weights = [19_595, 38_470, 7_471].map(|weight| arch::_mm512_set1_epi32(weight));
    // Match Default's zero-bias Q16 threshold after per-channel float-to-u8 rounding.
    let cutoff = arch::_mm512_set1_epi32(8_388_607);
    let one = arch::_mm512_set1_ps(1.0);
    let zero = arch::_mm512_setzero_ps();
    let scale = arch::_mm512_set1_ps(255.0);
    let half = arch::_mm512_set1_ps(0.5);
    for offset in (0..pixels).step_by(BLOCK_PIXELS) {
        // SAFETY: complete RGB(A) blocks contain every gathered source lane and
        // each iteration writes the matching sixteen-byte output block.
        unsafe {
            let base = source.add(offset * CHANNELS as usize);
            let red = rounded_u8_from_f32(
                load_f32_channel(base, lanes, CHANNELS, 0),
                one,
                zero,
                scale,
                half,
            );
            let green = rounded_u8_from_f32(
                load_f32_channel(base, lanes, CHANNELS, 1),
                one,
                zero,
                scale,
                half,
            );
            let blue = rounded_u8_from_f32(
                load_f32_channel(base, lanes, CHANNELS, 2),
                one,
                zero,
                scale,
                half,
            );
            let luminance = arch::_mm512_add_epi32(
                arch::_mm512_add_epi32(
                    arch::_mm512_mullo_epi32(red, weights[0]),
                    arch::_mm512_mullo_epi32(green, weights[1]),
                ),
                arch::_mm512_mullo_epi32(blue, weights[2]),
            );
            let mask = arch::_mm512_cmpgt_epi32_mask(luminance, cutoff);
            binary::store_binary_mask(output.as_mut_ptr().add(offset), mask);
        }
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_f32_channel(
    source: *const f32,
    lanes: arch::__m512i,
    channels: i32,
    channel: i32,
) -> arch::__m512 {
    let indices = arch::_mm512_add_epi32(
        arch::_mm512_mullo_epi32(lanes, arch::_mm512_set1_epi32(channels)),
        arch::_mm512_set1_epi32(channel),
    );
    // SAFETY: callers provide complete interleaved blocks and bounded channel indices.
    unsafe { arch::_mm512_i32gather_ps(indices, source, 4) }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Rounds normalized RGB32F values with the existing float-to-byte semantics.
///
/// # Safety
/// AVX-512F must be available; `sample` is a gathered float vector and the
/// constants hold one, zero, 255, and one half respectively.
#[target_feature(enable = "avx512f")]
unsafe fn rounded_u8_from_f32(
    sample: arch::__m512,
    one: arch::__m512,
    zero: arch::__m512,
    scale: arch::__m512,
    half: arch::__m512,
) -> arch::__m512i {
    // Ordered comparison sends NaN and values >= 1 to one, like `normalize_float`;
    // the max with zero clamps finite negative inputs before scaling.
    let below_one = arch::_mm512_cmp_ps_mask(sample, one, arch::_CMP_LT_OQ);
    let normalized = arch::_mm512_mask_blend_ps(below_one, one, sample);
    let nonnegative = arch::_mm512_max_ps(normalized, zero);
    let scaled = arch::_mm512_mul_ps(nonnegative, scale);
    let truncated = arch::_mm512_cvttps_epi32(scaled);
    // Compare the exact fractional part so f32 addition cannot round a value
    // immediately below a half up to the tie before Rust's round-away step.
    let fraction = arch::_mm512_sub_ps(scaled, arch::_mm512_cvtepi32_ps(truncated));
    let round_up = arch::_mm512_cmp_ps_mask(fraction, half, arch::_CMP_GE_OQ);
    arch::_mm512_add_epi32(truncated, arch::_mm512_maskz_set1_epi32(round_up, 1))
}
