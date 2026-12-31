//! AVX-512F HSV conversions to exact four-byte color modes.

#![allow(unsafe_code)] // The selected HSV strategy owns this AVX-512F call.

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
            "HSV selected an undeclared four-byte target".into(),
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
    let output = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != input.total_bytes() || input.total_pixels() < 16 {
        return Err(PilError::InternalError(
            "HSV four-byte AVX-512F source does not satisfy its selected layout".into(),
        ));
    }

    let factors = crate::color::hsv_factors();
    if factors.len() != 256 * 256 {
        return Err(PilError::InternalError(
            "HSV AVX-512F factor table has an invalid extent".into(),
        ));
    }
    let pixels = input.total_pixels();
    let blocks = pixels / binary::PIXELS_PER_BLOCK;
    let vector_pixels = blocks * binary::PIXELS_PER_BLOCK;
    let mut bytes = output.try_alloc_buffer()?;
    // SAFETY: exact source/output extents and a complete AVX-512F block are
    // validated above; the selected context guarantees AVX-512F availability.
    unsafe { convert_blocks::<CMYK>(source.as_raw(), factors, &mut bytes, blocks) };
    for pixel in vector_pixels..pixels {
        let source_offset = pixel * 3;
        let rgb = crate::color::hsv_pixel_to_rgb(
            source.as_raw()[source_offset],
            source.as_raw()[source_offset + 1],
            source.as_raw()[source_offset + 2],
        );
        store_pixel::<CMYK>(&mut bytes[pixel * 4..pixel * 4 + 4], rgb);
    }
    binary::record_execution(blocks, blocks + pixels - vector_pixels);

    let image = RgbaImage::from_raw(source.width(), source.height(), bytes)
        .ok_or_else(|| PilError::InternalError("HSV four-byte output shape mismatch".into()))?;
    match target {
        Mode::ImageRgba8 => Ok(DynamicImage::ImageRgba8(image)),
        Mode::ImageRgbx8 => Ok(DynamicImage::ImageRgbx8(image)),
        Mode::ImageCmyk8 => Ok(DynamicImage::ImageCmyk8(image)),
        Mode::ImageRgbPremultiplied8 => Ok(DynamicImage::ImageRgbPremultiplied8(image)),
        _ => Err(PilError::InternalError(
            "HSV selected an undeclared four-byte target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(selection: &StrategySelection, target: Mode) -> Result<(), PilError> {
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageHsv8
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
            "HSV four-byte Convert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Packs gathered RGB lanes and computes each block's last pixel scalarly.
///
/// # Safety
/// AVX-512F must be available. Each block has 48 initialized source bytes and
/// 64 writable output bytes; the factor table contains 65,536 entries.
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks<const CMYK: bool>(
    source: &[u8],
    factors: &[[f32; 3]],
    output: &mut [u8],
    blocks: usize,
) {
    // SAFETY: the safe caller validated the complete block extents and the
    // operation selector chose this leaf only on an AVX-512F-capable CPU.
    unsafe {
        let output_alpha = arch::_mm512_slli_epi32::<24>(arch::_mm512_set1_epi32(255));
        let zero = arch::_mm512_setzero_si512();
        let channel_max = arch::_mm512_set1_epi32(255);
        for block in 0..blocks {
            let pixel_offset = block * binary::PIXELS_PER_BLOCK;
            let byte_offset = pixel_offset * 3;
            let (mut red, mut green, mut blue) =
                super::convert_impl::hsv_rgb_lanes(source, factors, byte_offset);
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
            store_pixel::<CMYK>(
                &mut output[(pixel_offset + 15) * 4..(pixel_offset + 16) * 4],
                crate::color::hsv_pixel_to_rgb(tail[0], tail[1], tail[2]),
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
