//! AVX-512F RGB24-to-LA and RGB24-to-La strategies.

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
use crate::raster::{DynamicImage, GrayAlphaImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;

/// Executes the selected RGB8-to-LA/La AVX-512F strategy.
///
/// # Safety
/// `selection` must be admitted by the RGB8 Convert support contract after
/// the execution context confirms AVX-512F is available on the current CPU.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection)?;
    let source_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    if source.as_raw().len() != source_dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "RGB8-to-LA/La AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = output_dimensions.try_alloc_buffer()?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;
    // SAFETY: checked extents provide 48 source bytes and 32 output bytes per block.
    unsafe { convert_blocks(source.as_raw(), &mut output, vector_blocks) };
    for block in 0..vector_blocks {
        write_scalar_pixel(source.as_raw(), &mut output, block * PIXELS_PER_BLOCK + 15);
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), &mut output, pixel);
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (vector_blocks + pixels - vector_pixels) as u64,
    );
    let image = GrayAlphaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB8-to-LA/La output shape mismatch".into()))?;
    match target {
        Mode::ImageLumaA8 => Ok(DynamicImage::ImageLumaA8(image)),
        Mode::ImageLaPremultiplied8 => Ok(DynamicImage::ImageLaPremultiplied8(image)),
        _ => Err(PilError::InternalError(
            "RGB8-to-LA/La selected an undeclared target".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if !matches!(target, Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageRgb8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard
            != (StrategyGuard::ConvertRgb24Avx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "RGB8-to-LA/La received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize) {
    let source_offset = pixel * 3;
    let output_offset = pixel * 2;
    let luma = crate::color::grayscale_rgb_pixel(&source[source_offset..source_offset + 3], 32_768);
    output[output_offset..output_offset + 2].copy_from_slice(&[luma, u8::MAX]);
}

/// Writes fifteen rounded luma-alpha samples per complete RGB24 block.
///
/// # Safety
/// AVX-512F must be available; each block contains 48 readable input bytes
/// and 32 writable output bytes.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], output: &mut [u8], blocks: usize) {
    for block in 0..blocks {
        let pixel_offset = block * PIXELS_PER_BLOCK;
        // SAFETY: this block begins within the checked complete input span.
        let luma = unsafe { super::rgb24::rounded_luma(source.as_ptr().add(pixel_offset * 3)) };
        // SAFETY: AVX-512F narrows sixteen dwords to sixteen writable u16 values.
        unsafe {
            let alpha = arch::_mm512_set1_epi32(0xff00);
            let packed = arch::_mm512_or_si512(luma, alpha);
            let pixels = arch::_mm512_cvtepi32_epi16(packed);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(pixel_offset * 2).cast(), pixels);
        }
    }
}
