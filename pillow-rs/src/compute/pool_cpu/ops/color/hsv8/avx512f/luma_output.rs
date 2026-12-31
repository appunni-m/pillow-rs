//! AVX-512F HSV outputs whose exact strategy is derived from rounded RGB luma.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by prepared AVX-512F strategies"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::rgb_luma_avx512f::rounded_luma_lanes;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, GrayImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;

/// Executes HSV-to-L, LA, La, or I;16 using the selected AVX-512F strategy.
///
/// # Safety
/// The selection must be admitted for this source and target by Convert after
/// the injected execution context confirms AVX-512F on the host.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    let input = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let pixels = input.total_pixels();
    if source.as_raw().len() != input.total_bytes() || pixels < PIXELS_PER_BLOCK {
        return Err(PilError::InternalError(
            "HSV luma AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    let factors = crate::color::hsv_factors();
    if factors.len() != 256 * 256 {
        return Err(PilError::InternalError(
            "HSV AVX-512F factor table has an invalid extent".into(),
        ));
    }

    let blocks = pixels / PIXELS_PER_BLOCK;
    let vector_pixels = blocks * PIXELS_PER_BLOCK;
    match target {
        Mode::ImageLuma8 => execute_luma8(source, factors, blocks, vector_pixels, pixels),
        Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8 => {
            execute_luma_alpha8(source, target, factors, blocks, vector_pixels, pixels)
        }
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            execute_i16(source, target, factors, blocks, vector_pixels, pixels)
        }
        _ => Err(PilError::InternalError(
            "HSV selected an undeclared AVX-512F luma target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_luma8(
    source: &RgbImage,
    factors: &[[f32; 3]],
    blocks: usize,
    vector_pixels: usize,
    pixels: usize,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let mut output = dims.try_alloc_buffer()?;
    // SAFETY: the caller validated exact input storage, complete vector blocks,
    // factor-table extent, and the selected AVX-512F context.
    unsafe { store_luma_blocks::<false>(source.as_raw(), factors, &mut output, blocks) };
    write_scalar_bytes(source.as_raw(), &mut output, vector_pixels, pixels, 1);
    record_execution(blocks, vector_pixels, pixels);
    let image = GrayImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("HSV-to-L output shape mismatch".into()))?;
    Ok(DynamicImage::ImageLuma8(image))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_luma_alpha8(
    source: &RgbImage,
    target: Mode,
    factors: &[[f32; 3]],
    blocks: usize,
    vector_pixels: usize,
    pixels: usize,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let mut output = dims.try_alloc_buffer()?;
    // SAFETY: the caller validated exact input storage, complete vector blocks,
    // factor-table extent, and the selected AVX-512F context.
    unsafe { store_luma_blocks::<true>(source.as_raw(), factors, &mut output, blocks) };
    write_scalar_bytes(source.as_raw(), &mut output, vector_pixels, pixels, 2);
    record_execution(blocks, vector_pixels, pixels);
    let image = GrayAlphaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("HSV-to-LA output shape mismatch".into()))?;
    match target {
        Mode::ImageLumaA8 => Ok(DynamicImage::ImageLumaA8(image)),
        Mode::ImageLaPremultiplied8 => Ok(DynamicImage::ImageLaPremultiplied8(image)),
        _ => Err(PilError::InternalError(
            "HSV selected an undeclared AVX-512F luma-alpha target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_i16(
    source: &RgbImage,
    target: Mode,
    factors: &[[f32; 3]],
    blocks: usize,
    vector_pixels: usize,
    pixels: usize,
) -> Result<DynamicImage, PilError> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(pixels)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.resize(pixels, 0u16);
    // SAFETY: the caller validated exact input storage, complete vector blocks,
    // factor-table extent, and the selected AVX-512F context.
    unsafe { store_i16_blocks(source.as_raw(), factors, &mut output, blocks) };
    for pixel in vector_pixels..pixels {
        output[pixel] = u16::from(scalar_luma(source.as_raw(), pixel));
    }
    record_execution(blocks, vector_pixels, pixels);
    crate::compute::pool_cpu::ops::color::helpers::convert::luma16::from_u16_buffer(
        source.width(),
        source.height(),
        target,
        output,
    )
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if !matches!(
        target,
        Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageLaPremultiplied8
            | Mode::ImageI16
            | Mode::ImageI16L
            | Mode::ImageI16B
            | Mode::ImageI16N
    ) || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageHsv8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::ConvertRgb24Avx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "HSV luma output received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn record_execution(blocks: usize, vector_pixels: usize, pixels: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail((blocks + pixels - vector_pixels) as u64);
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn write_scalar_bytes(
    source: &[u8],
    output: &mut [u8],
    start_pixel: usize,
    pixels: usize,
    bytes_per_pixel: usize,
) {
    for pixel in start_pixel..pixels {
        let destination = pixel * bytes_per_pixel;
        output[destination] = scalar_luma(source, pixel);
        if bytes_per_pixel == 2 {
            output[destination + 1] = u8::MAX;
        }
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn scalar_luma(source: &[u8], pixel: usize) -> u8 {
    let offset = pixel * 3;
    let [red, green, blue] =
        crate::color::hsv_pixel_to_rgb(source[offset], source[offset + 1], source[offset + 2]);
    crate::color::rgb_to_luma_u8(red, green, blue)
}

/// Writes complete L/LA blocks from rounded HSV-to-RGB vector lanes.
///
/// # Safety
/// AVX-512F must be available; source, factor table, and target-sized output
/// must cover all `blocks` complete sixteen-pixel blocks.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn store_luma_blocks<const WITH_ALPHA: bool>(
    source: &[u8],
    factors: &[[f32; 3]],
    output: &mut [u8],
    blocks: usize,
) {
    for block in 0..blocks {
        let pixel = block * PIXELS_PER_BLOCK;
        let input_offset = pixel * 3;
        // SAFETY: caller validates a complete 48-byte input block and the
        // factor-table extent; the gathered final lane is masked.
        let luma = unsafe { luma_lanes(source, factors, input_offset) };
        // SAFETY: the checked output has sixteen one-byte or two-byte samples
        // per block, and AVX-512F narrows the vector to that exact extent.
        unsafe {
            if WITH_ALPHA {
                let alpha = arch::_mm512_set1_epi32(0xff00);
                let packed = arch::_mm512_or_si512(luma, alpha);
                let pixels = arch::_mm512_cvtepi32_epi16(packed);
                arch::_mm256_storeu_si256(output.as_mut_ptr().add(pixel * 2).cast(), pixels);
                let last = pixel + PIXELS_PER_BLOCK - 1;
                output[last * 2] = scalar_luma(source, last);
                output[last * 2 + 1] = u8::MAX;
            } else {
                let bytes = arch::_mm512_cvtepi32_epi8(luma);
                arch::_mm_storeu_si128(output.as_mut_ptr().add(pixel).cast(), bytes);
                let last = pixel + PIXELS_PER_BLOCK - 1;
                output[last] = scalar_luma(source, last);
            }
        }
    }
}

/// Writes complete I;16 blocks from rounded HSV-to-RGB vector lanes.
///
/// # Safety
/// AVX-512F must be available; source, factor table, and output must cover all
/// `blocks` complete sixteen-pixel blocks.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn store_i16_blocks(source: &[u8], factors: &[[f32; 3]], output: &mut [u16], blocks: usize) {
    for block in 0..blocks {
        let pixel = block * PIXELS_PER_BLOCK;
        let input_offset = pixel * 3;
        // SAFETY: caller validates a complete 48-byte input block and the
        // factor-table extent; the gathered final lane is masked.
        let luma = unsafe { luma_lanes(source, factors, input_offset) };
        // SAFETY: the output contains sixteen initialized u16 slots per block.
        unsafe {
            let samples = arch::_mm512_cvtepi32_epi16(luma);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(pixel).cast(), samples);
        }
        let last = pixel + PIXELS_PER_BLOCK - 1;
        output[last] = u16::from(scalar_luma(source, last));
    }
}

/// Calculates rounded Pillow L values for the first fifteen packed HSV pixels.
///
/// # Safety
/// AVX-512F must be available. `byte_offset` must address a complete 48-byte
/// HSV block in `source`, and `factors` must contain 65,536 entries.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn luma_lanes(source: &[u8], factors: &[[f32; 3]], byte_offset: usize) -> arch::__m512i {
    // SAFETY: caller guarantees one complete packed block; its gather masks
    // lane fifteen so the source read remains inside this 48-byte extent.
    let (red, green, blue) =
        unsafe { super::convert_impl::hsv_rgb_lanes(source, factors, byte_offset) };
    // SAFETY: hsv_rgb_lanes returns exact channel integers in 0..=255.
    unsafe { rounded_luma_lanes(red, green, blue) }
}
