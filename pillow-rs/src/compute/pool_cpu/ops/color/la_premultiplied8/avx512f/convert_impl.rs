//! AVX-512F La-to-LA conversion strategy.

#![allow(unsafe_code)] // Safe entry validates the exact strategy and host capability.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::bytes::unpremultiply::avx512f::{
    ALPHA_RECIPROCALS, unpremultiply_byte_lanes,
};
use crate::compute::registry::support::{
    Architecture, Backend, OperationId, StrategyGuard, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const PIXELS_PER_BLOCK: usize = 16;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayAlphaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    let pixels = dimensions.total_pixels();
    if target != Mode::ImageLumaA8 || source.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "La AVX-512F source or target layout is invalid".into(),
        ));
    }
    validate_selection(&selection)?;

    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let mut output = dimensions.try_alloc_buffer()?;
    // SAFETY: the checked extent covers each complete 16-pixel input and output block.
    unsafe { unpremultiply_blocks(source.as_raw().as_ptr(), output.as_mut_ptr(), vector_pixels) };
    for pixel in vector_pixels..pixels {
        let input = pixel * 2;
        let luma =
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::unpremultiply_byte(
                source.as_raw()[input],
                source.as_raw()[input + 1],
            );
        output[input] = luma;
        output[input + 1] = source.as_raw()[input + 1];
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    GrayAlphaImage::from_raw(source.width(), source.height(), output)
        .map(DynamicImage::ImageLumaA8)
        .ok_or_else(|| PilError::InternalError("La AVX-512F output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(selection: &StrategySelection) -> Result<(), PilError> {
    let expected_guard = StrategyGuard::ConvertTargetPixelsAvx512F {
        target_mode: Mode::ImageLumaA8,
        source_bytes_per_pixel: 2,
        minimum_pixels: PIXELS_PER_BLOCK,
    };
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != Mode::ImageLaPremultiplied8
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard != expected_guard
    {
        return Err(PilError::InternalError(
            "La Convert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn unpremultiply_blocks(source: *const u8, output: *mut u8, pixels: usize) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: the guard bounds the 32-byte load and store to complete pixel blocks.
        unsafe {
            let packed = arch::_mm256_loadu_si256(source.add(offset * 2).cast());
            let pixels = arch::_mm512_cvtepu16_epi32(packed);
            let luma = arch::_mm512_and_si512(pixels, arch::_mm512_set1_epi32(0xff));
            let alpha = arch::_mm512_and_si512(
                arch::_mm512_srli_epi32(pixels, 8),
                arch::_mm512_set1_epi32(0xff),
            );
            let reciprocal = arch::_mm512_i32gather_epi32(alpha, ALPHA_RECIPROCALS.as_ptr(), 4);
            let unpremultiplied = unpremultiply_byte_lanes(luma, alpha, reciprocal);
            let packed = arch::_mm512_or_si512(unpremultiplied, arch::_mm512_slli_epi32(alpha, 8));
            let narrowed = arch::_mm512_cvtepi32_epi16(packed);
            arch::_mm256_storeu_si256(output.add(offset * 2).cast(), narrowed);
        }
    }
}
