//! AVX-512F gather of Pillow's clamped I32-to-L lookup table.

#![allow(unsafe_code)]

use crate::checked_dims::CheckedDims;
use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::GrayImage;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::registry::support::{OperationId, StrategyGuard};
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::{Architecture, Backend};
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::raster::Mode;
#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
const PIXELS_PER_BLOCK: usize = 16;
const SOURCE_CHANNELS: usize = 4;
const LUT_ENTRIES: usize = 65_536;

pub(crate) struct Kernel<'a> {
    source: &'a [u8],
    lut: &'a [u8],
    padded_lut: Vec<u8>,
    width: u32,
    height: u32,
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    source: &'a [u8],
    width: u32,
    height: u32,
    lut: &'a [u8],
) -> Result<Kernel<'a>, PilError> {
    validate_source(source, width, height, lut)?;
    let padded_len = lut
        .len()
        .checked_add(3)
        .ok_or_else(|| PilError::InternalError("Point I32 LUT extent overflowed".into()))?;
    let mut padded_lut = try_buffer_with_capacity(padded_len)?;
    padded_lut.extend_from_slice(lut);
    padded_lut.extend_from_slice(&[0; 3]);
    Ok(Kernel {
        source,
        lut,
        padded_lut,
        width,
        height,
    })
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn validate_source(source: &[u8], width: u32, height: u32, lut: &[u8]) -> Result<(), PilError> {
    if lut.len() != LUT_ENTRIES {
        return Err(PilError::InternalError(
            "Point I32 AVX-512F received an invalid LUT".into(),
        ));
    }
    let dims = CheckedDims::new_allow_empty(width, height, SOURCE_CHANNELS as u8)?;
    if source.len() != dims.total_bytes() {
        return Err(PilError::InternalError(
            "Point I32 AVX-512F source storage did not match its dimensions".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    kernel: Kernel<'_>,
    selection: &StrategySelection,
    context: &ExecutionContext,
) -> Result<GrayImage, PilError> {
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        let Kernel {
            source,
            lut,
            padded_lut,
            width,
            height,
        } = kernel;
        let _ = (source, lut, padded_lut, width, height, selection, context);
        return Err(PilError::InternalError(
            "Point I32 AVX-512F strategy is unavailable on this target".into(),
        ));
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        validate_selection(selection, context)?;
        validate_source(kernel.source, kernel.width, kernel.height, kernel.lut)?;
        let mut output = GrayImage::try_new(kernel.width, kernel.height)?;
        let output_bytes = output.as_mut();
        let pixels = output_bytes.len();
        let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
        // SAFETY: strategy validation checks the injected CPU/AVX-512F context
        // and the exact operation, mode, and full-block request guard.
        unsafe {
            map_blocks(
                kernel.source,
                &kernel.padded_lut,
                output_bytes,
                vector_pixels,
            );
        }
        map_tail(kernel.source, kernel.lut, output_bytes, vector_pixels);
        record(pixels, vector_pixels);
        Ok(output)
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn validate_selection(
    selection: &StrategySelection,
    context: &ExecutionContext,
) -> Result<(), PilError> {
    let implementation = selection.implementation;
    let expected_guard = StrategyGuard::NativePointwiseBytesAtLeast {
        channels: SOURCE_CHANNELS as u8,
        minimum_bytes: PIXELS_PER_BLOCK * SOURCE_CHANNELS,
    };
    if context.backend() != Backend::Cpu
        || context.architecture() != Architecture::Avx512F
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !context.permits_architecture(Architecture::Avx512F)
        || !context.supports_architecture(Architecture::Avx512F)
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::PointModeOutput
        || implementation.mode != Mode::ImageI32
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != expected_guard
    {
        return Err(PilError::InternalError(
            "Point I32 AVX-512F received an ineligible strategy selection".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn map_tail(source: &[u8], lut: &[u8], output: &mut [u8], start: usize) {
    for (destination, sample) in output[start..]
        .iter_mut()
        .zip(source[start * SOURCE_CHANNELS..].chunks_exact(SOURCE_CHANNELS))
    {
        let sample = i32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]])
            .clamp(0, (LUT_ENTRIES - 1) as i32) as usize;
        *destination = lut[sample];
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn record(pixels: usize, vector_pixels: usize) {
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    crate::compute::record_pipeline_operation_path("avx512f-i32-point-to-luma");
}

/// Maps complete sixteen-sample blocks to byte results.
///
/// # Safety
/// AVX-512F must be available; `pixels` must be a multiple of sixteen and the
/// source and destination must contain that many complete samples. The padded
/// table must allow every 4-byte gather at a clamped LUT index.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn map_blocks(source: &[u8], lut: &[u8], output: &mut [u8], pixels: usize) {
    let zero = arch::_mm512_setzero_si512();
    let maximum = arch::_mm512_set1_epi32((LUT_ENTRIES - 1) as i32);
    let byte_mask = arch::_mm512_set1_epi32(0xff);
    for pixel in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: caller validates exact native storage and rounds `pixels`
        // down to complete 16-pixel blocks. The LUT has three readable pad bytes.
        unsafe {
            let source_block = source.as_ptr().add(pixel * SOURCE_CHANNELS).cast();
            let samples = arch::_mm512_loadu_si512(source_block);
            let indices = arch::_mm512_min_epi32(arch::_mm512_max_epi32(samples, zero), maximum);
            let gathered = arch::_mm512_i32gather_epi32(indices, lut.as_ptr().cast(), 1);
            let values = arch::_mm512_and_si512(gathered, byte_mask);
            let packed = arch::_mm512_cvtepi32_epi8(values);
            arch::_mm_storeu_si128(output.as_mut_ptr().add(pixel).cast(), packed);
        }
    }
}
