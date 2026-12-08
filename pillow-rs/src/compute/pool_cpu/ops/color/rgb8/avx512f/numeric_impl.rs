//! AVX-512F RGB24-to-I/F strategies.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by the prepared AVX-512F strategy"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::pixel;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage, RgbaImage};

const PIXELS_PER_BLOCK: usize = 16;

/// Executes the selected RGB8-to-I/F AVX-512F strategy.
///
/// # Safety
/// The caller must pass a selection admitted by RGB8 Convert after the
/// execution context confirms AVX-512F is available on the current CPU.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    let source_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != source_dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGB8-to-I/F AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = output_dimensions.try_alloc_buffer()?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;
    // SAFETY: admission validates AVX-512F and exact source storage. Each full
    // block has 48 readable RGB bytes and sixteen writable four-byte outputs.
    unsafe {
        match target {
            Mode::ImageI32 => {
                i32_blocks(source.as_raw().as_ptr(), output.as_mut_ptr(), vector_blocks)
            }
            Mode::ImageF32 => {
                f32_blocks(source.as_raw().as_ptr(), output.as_mut_ptr(), vector_blocks)
            }
            _ => {
                return Err(PilError::InternalError(
                    "RGB8-to-I/F selected an undeclared AVX-512F target".into(),
                ));
            }
        }
    }
    write_scalar_pixels(
        source,
        target,
        &mut output,
        (0..vector_blocks).map(|block| (block + 1) * PIXELS_PER_BLOCK - 1),
    );
    write_scalar_pixels(source, target, &mut output, vector_pixels..pixels);
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (vector_blocks + pixels - vector_pixels) as u64,
    );
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB8-to-I/F output shape mismatch".into()))?;
    match target {
        Mode::ImageI32 => Ok(DynamicImage::ImageI32(image)),
        Mode::ImageF32 => Ok(DynamicImage::ImageF32(image)),
        _ => Err(PilError::InternalError(
            "RGB8-to-I/F selected an undeclared AVX-512F target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if !matches!(target, Mode::ImageI32 | Mode::ImageF32)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageRgb8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertFourByteAvx512F {
                target_mode: target,
                source_bytes_per_pixel: 3,
            })
    {
        return Err(PilError::InternalError(
            "RGB8-to-I/F received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn write_scalar_pixels(
    source: &RgbImage,
    target: Mode,
    output: &mut [u8],
    pixel_indices: impl IntoIterator<Item = usize>,
) {
    for pixel_index in pixel_indices {
        let offset = pixel_index * 3;
        let output_offset = pixel_index * 4;
        let channels = &source.as_raw()[offset..offset + 3];
        let value = match target {
            Mode::ImageI32 => pixel::scalar_i32_rgb(channels[0], channels[1], channels[2]),
            Mode::ImageF32 => pixel::scalar_f32_rgb(channels[0], channels[1], channels[2]),
            _ => unreachable!("validated I/F target"),
        };
        output[output_offset..output_offset + 4].copy_from_slice(&value);
    }
}

/// Stores rounded RGB-to-I values for complete 16-pixel blocks.
///
/// # Safety
/// AVX-512F must be available; source and output must cover every complete block.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn i32_blocks(source: *const u8, output: *mut u8, blocks: usize) {
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: the caller provides a complete 48-byte input and 64-byte output block.
        unsafe {
            let luma = super::rgb24::rounded_luma(source.add(pixel_offset * 3));
            arch::_mm512_storeu_si512(output.add(pixel_offset * 4).cast(), luma);
        }
    }
}

/// Stores Pillow's float32 weighted RGB mean for complete 16-pixel blocks.
///
/// # Safety
/// AVX-512F must be available; source and output must cover every complete block.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn f32_blocks(source: *const u8, output: *mut u8, blocks: usize) {
    // `setr` preserves argument order from lane 0; ascending offsets retain pixel order.
    let offsets =
        arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    let red_weight = arch::_mm512_set1_epi32(299);
    let green_weight = arch::_mm512_set1_epi32(587);
    let blue_weight = arch::_mm512_set1_epi32(114);
    let divisor = arch::_mm512_set1_ps(1000.0);
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: each block has 48 input bytes; lane 15 is masked and output is 64 bytes.
        unsafe {
            let packed = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                offsets,
                source.add(pixel_offset * 3).cast(),
                1,
            );
            let red = arch::_mm512_and_si512(packed, byte_mask);
            let green = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
            let blue = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
            let red = arch::_mm512_mullo_epi32(red, red_weight);
            let green = arch::_mm512_mullo_epi32(green, green_weight);
            let blue = arch::_mm512_mullo_epi32(blue, blue_weight);
            let sum = arch::_mm512_add_epi32(arch::_mm512_add_epi32(red, green), blue);
            let values = arch::_mm512_div_ps(arch::_mm512_cvtepi32_ps(sum), divisor);
            arch::_mm512_storeu_ps(output.add(pixel_offset * 4).cast(), values);
        }
    }
}
