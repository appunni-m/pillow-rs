//! AVX-512F RGB24 conversions to four-byte pixel modes.

#![allow(
    unsafe_code,
    reason = "intrinsics are guarded by the prepared AVX-512F strategy"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::compute::{
    Architecture,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage, RgbaImage};

const PIXELS_PER_BLOCK: usize = 16;
const VECTOR_LANES: u16 = 0x7fff;

/// Executes a selected RGB8-to-four-byte AVX-512F strategy.
///
/// # Safety
/// `selection` must come from the RGB8 Convert support contract after the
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
            "RGB8-to-four-byte AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = output_dimensions.try_alloc_buffer()?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;

    // SAFETY: the prepared selection proves AVX-512F availability. Checked
    // dimensions provide complete source and output blocks for every iteration.
    unsafe {
        if target == Mode::ImageCmyk8 {
            convert_blocks::<true>(source.as_raw(), &mut output, vector_blocks);
        } else {
            convert_blocks::<false>(source.as_raw(), &mut output, vector_blocks);
        }
    }
    for block in 0..vector_blocks {
        write_scalar_pixel(
            source.as_raw(),
            &mut output,
            block * PIXELS_PER_BLOCK + 15,
            target,
        );
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), &mut output, pixel, target);
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (vector_blocks + pixels - vector_pixels) as u64,
    );
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB8 four-byte output shape mismatch".into()))?;
    match target {
        Mode::ImageCmyk8 => Ok(DynamicImage::ImageCmyk8(image)),
        Mode::ImageRgba8 => Ok(DynamicImage::ImageRgba8(image)),
        Mode::ImageRgbPremultiplied8 => Ok(DynamicImage::ImageRgbPremultiplied8(image)),
        Mode::ImageRgbx8 => Ok(DynamicImage::ImageRgbx8(image)),
        _ => Err(PilError::InternalError(
            "RGB8 four-byte conversion selected an undeclared target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if !matches!(
        target,
        Mode::ImageCmyk8 | Mode::ImageRgba8 | Mode::ImageRgbPremultiplied8 | Mode::ImageRgbx8
    ) || selection.requested_backend != Backend::Cpu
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
            "RGB8 four-byte conversion received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize, target: Mode) {
    let source_offset = pixel * 3;
    let output_offset = pixel * 4;
    let channels = [
        source[source_offset],
        source[source_offset + 1],
        source[source_offset + 2],
    ];
    let output_pixel = if target == Mode::ImageCmyk8 {
        [
            u8::MAX - channels[0],
            u8::MAX - channels[1],
            u8::MAX - channels[2],
            0,
        ]
    } else {
        [channels[0], channels[1], channels[2], u8::MAX]
    };
    output[output_offset..output_offset + 4].copy_from_slice(&output_pixel);
}

/// Gathers fifteen RGB triplets and writes their exact four-byte outputs.
///
/// # Safety
/// AVX-512F must be available. Each block has 48 readable RGB bytes and 64
/// writable output bytes; gather lane 15 is masked for scalar handling.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks<const CMYK: bool>(source: &[u8], output: &mut [u8], blocks: usize) {
    // SAFETY: target and slices were checked before entering this leaf.
    unsafe {
        let offsets =
            arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
        let byte_mask = arch::_mm512_set1_epi32(0xff);
        let maximum = arch::_mm512_set1_epi32(255);
        let fourth = if CMYK {
            arch::_mm512_setzero_si512()
        } else {
            arch::_mm512_slli_epi32::<24>(maximum)
        };
        for block in 0..blocks {
            let pixel_offset = block * PIXELS_PER_BLOCK;
            let byte_offset = pixel_offset * 3;
            // SAFETY: active lanes read offsets 0..=42 in this 48-byte block.
            let packed_rgb = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                VECTOR_LANES,
                offsets,
                source.as_ptr().add(byte_offset).cast(),
                1,
            );
            let mut red = arch::_mm512_and_si512(packed_rgb, byte_mask);
            let mut green =
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed_rgb, 8), byte_mask);
            let mut blue =
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed_rgb, 16), byte_mask);
            if CMYK {
                red = arch::_mm512_sub_epi32(maximum, red);
                green = arch::_mm512_sub_epi32(maximum, green);
                blue = arch::_mm512_sub_epi32(maximum, blue);
            }
            let packed_output = arch::_mm512_or_si512(
                arch::_mm512_or_si512(red, arch::_mm512_slli_epi32::<8>(green)),
                arch::_mm512_or_si512(arch::_mm512_slli_epi32::<16>(blue), fourth),
            );
            arch::_mm512_storeu_si512(
                output.as_mut_ptr().add(pixel_offset * 4).cast(),
                packed_output,
            );
        }
    }
}
