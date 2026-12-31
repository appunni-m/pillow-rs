//! AVX-512F YCbCr conversions to exact four-byte target modes.

#![allow(unsafe_code)] // The selected YCbCr strategy owns the AVX-512F call.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f as binary;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, registry::support::Backend};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match target {
        Mode::ImageRgba8 | Mode::ImageRgbx8 | Mode::ImageRgbPremultiplied8 => {
            execute_four_byte::<false>(source, target, selection)
        }
        Mode::ImageCmyk8 => execute_four_byte::<true>(source, target, selection),
        _ => Err(PilError::InternalError(
            "YCbCr selected an undeclared four-byte target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn execute_four_byte<const CMYK: bool>(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(&selection, target)?;
    let input = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let output_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != input.total_bytes() || input.total_pixels() < 16 {
        return Err(PilError::InternalError(
            "YCbCr four-byte AVX-512F source does not satisfy its selected layout".into(),
        ));
    }
    let pixels = input.total_pixels();
    let blocks = pixels / binary::PIXELS_PER_BLOCK;
    let vector_pixels = blocks * binary::PIXELS_PER_BLOCK;
    let mut output = output_dims.try_alloc_buffer()?;
    // SAFETY: the selection and dimensions fix the exact source and target
    // layouts; each block reads 48 source bytes and writes 64 output bytes.
    unsafe { convert_blocks::<CMYK>(source.as_raw(), &mut output, blocks) };
    for pixel in vector_pixels..pixels {
        let source_offset = pixel * 3;
        let [red, green, blue] = crate::color::ycbcr_pixel_to_rgb(
            source.as_raw()[source_offset],
            source.as_raw()[source_offset + 1],
            source.as_raw()[source_offset + 2],
        );
        store_pixel::<CMYK>(&mut output[pixel * 4..pixel * 4 + 4], [red, green, blue]);
    }
    binary::record_execution(blocks, blocks + pixels - vector_pixels);
    let image = RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("YCbCr four-byte output shape mismatch".into()))?;
    match target {
        Mode::ImageRgba8 => Ok(DynamicImage::ImageRgba8(image)),
        Mode::ImageRgbx8 => Ok(DynamicImage::ImageRgbx8(image)),
        Mode::ImageRgbPremultiplied8 => Ok(DynamicImage::ImageRgbPremultiplied8(image)),
        Mode::ImageCmyk8 => Ok(DynamicImage::ImageCmyk8(image)),
        _ => Err(PilError::InternalError(
            "YCbCr selected an undeclared four-byte target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(selection: &StrategySelection, target: Mode) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageYCbCr8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::ConvertFourByteAvx512F {
                target_mode: target,
                source_bytes_per_pixel: 3,
            })
    {
        return Err(PilError::InternalError(
            "YCbCr four-byte Convert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Packs fifteen gathered pixels and handles each block's final pixel scalarly.
///
/// # Safety
/// AVX-512F must be available. Every block needs 48 source bytes and 64 output
/// bytes; `blocks` must not exceed either slice's complete-block capacity.
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks<const CMYK: bool>(source: &[u8], output: &mut [u8], blocks: usize) {
    // SAFETY: this leaf is called only after exact AVX-512F and slice-span
    // validation; each loop iteration handles one complete input/output block.
    unsafe {
        let offsets =
            arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
        let byte_mask = arch::_mm512_set1_epi32(0xff);
        let output_alpha = arch::_mm512_slli_epi32::<24>(arch::_mm512_set1_epi32(255));
        let zero = arch::_mm512_setzero_si512();
        let channel_max = arch::_mm512_set1_epi32(255);
        for block in 0..blocks {
            let pixel_offset = block * binary::PIXELS_PER_BLOCK;
            let byte_offset = pixel_offset * 3;
            // SAFETY: each block has a validated 48-byte input span; the helper
            // masks its final gather lane before reading the three-byte pixel tail.
            let (mut red, mut green, mut blue) =
                { super::convert_impl::ycbcr_rgb_lanes(source, byte_offset, offsets, byte_mask) };
            if CMYK {
                red = arch::_mm512_sub_epi32(channel_max, red);
                green = arch::_mm512_sub_epi32(channel_max, green);
                blue = arch::_mm512_sub_epi32(channel_max, blue);
            }
            let fourth = if CMYK { zero } else { output_alpha };
            let packed = arch::_mm512_or_si512(
                arch::_mm512_or_si512(
                    red,
                    arch::_mm512_or_si512(
                        arch::_mm512_slli_epi32::<8>(green),
                        arch::_mm512_slli_epi32::<16>(blue),
                    ),
                ),
                fourth,
            );
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(pixel_offset * 4).cast(), packed);
            let tail = &source[byte_offset + 45..byte_offset + 48];
            let rgb = crate::color::ycbcr_pixel_to_rgb(tail[0], tail[1], tail[2]);
            store_pixel::<CMYK>(
                &mut output[(pixel_offset + 15) * 4..(pixel_offset + 16) * 4],
                rgb,
            );
        }
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn store_pixel<const CMYK: bool>(destination: &mut [u8], [red, green, blue]: [u8; 3]) {
    let channels = if CMYK {
        [u8::MAX - red, u8::MAX - green, u8::MAX - blue, 0]
    } else {
        [red, green, blue, u8::MAX]
    };
    destination.copy_from_slice(&channels);
}
