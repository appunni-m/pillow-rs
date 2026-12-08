//! AVX-512F RGB24-to-YCbCr strategy.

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
    pool_cpu::ops::color::helpers::convert::{
        native_rgb::{self, YcbcrTables},
        rgb24_pack_avx512f::store_rgb24_block,
        ycbcr_avx512f,
    },
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

const PIXELS_PER_BLOCK: usize = 16;
const VECTOR_LANES: u16 = 0x7fff;

/// Executes the selected RGB8-to-YCbCr AVX-512F strategy.
///
/// # Safety
/// `selection` must be admitted from this mode's support contract after the
/// execution context confirms AVX-512F is available on the current CPU.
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
            "RGB8-to-YCbCr AVX-512F source storage does not match its dimensions".into(),
        ));
    }
    let output_dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let pixels = output_dimensions.total_pixels();
    let mut output = output_dimensions.try_alloc_buffer()?;
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_blocks = vector_pixels / PIXELS_PER_BLOCK;
    let tables = native_rgb::ycbcr_tables();

    // SAFETY: the prepared selection proves AVX-512F availability. Checked
    // dimensions prove complete 48-byte RGB and 48-byte output blocks.
    unsafe {
        convert_blocks(source.as_raw(), &mut output, vector_blocks, tables);
    }
    for block in 0..vector_blocks {
        let final_pixel = block * PIXELS_PER_BLOCK + 15;
        write_scalar_pixel(source.as_raw(), &mut output, final_pixel, tables);
    }
    for pixel in vector_pixels..pixels {
        write_scalar_pixel(source.as_raw(), &mut output, pixel, tables);
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (vector_blocks + pixels - vector_pixels) as u64,
    );
    let image = RgbImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB8-to-YCbCr output shape mismatch".into()))?;
    Ok(DynamicImage::ImageYCbCr8(image))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn validate_selection(target: Mode, selection: &StrategySelection) -> Result<(), PilError> {
    if target != Mode::ImageYCbCr8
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
            "RGB8-to-YCbCr received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn write_scalar_pixel(source: &[u8], output: &mut [u8], pixel: usize, tables: YcbcrTables) {
    let source_offset = pixel * 3;
    let output_offset = pixel * 3;
    let [y, cb, cr] = native_rgb::ycbcr_pixel(
        source[source_offset],
        source[source_offset + 1],
        source[source_offset + 2],
        tables,
    );
    output[output_offset..output_offset + 3].copy_from_slice(&[y, cb, cr]);
}

/// Applies the table formula to fifteen RGB triplets in each complete block.
///
/// # Safety
/// AVX-512F must be available. Every block has 48 readable RGB bytes and 48
/// writable output bytes; the final gather lane is masked.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_blocks(source: &[u8], output: &mut [u8], blocks: usize, tables: YcbcrTables) {
    for block in 0..blocks {
        // SAFETY: the checked slice extents contain this complete 48-byte block.
        let (y, cb, cr) = unsafe { ycbcr_vectors(source.as_ptr().add(block * 48), tables) };
        // SAFETY: each table result is clamped to 0..=255, and the checked
        // output has a complete 48-byte block; the caller repairs masked lane 15.
        unsafe { store_rgb24_block(y, cb, cr, output.as_mut_ptr().add(block * 48)) };
    }
}

/// Gathers RGB bytes and applies Pillow's fixed-point YCbCr lookup tables.
///
/// # Safety
/// AVX-512F must be available; fifteen dword gather windows fit in the block.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn ycbcr_vectors(
    source: *const u8,
    tables: YcbcrTables,
) -> (arch::__m512i, arch::__m512i, arch::__m512i) {
    // SAFETY: lane 15 is disabled; the remaining dword windows end at byte 45.
    unsafe {
        // `setr` preserves argument order from lane 0; ascending offsets retain pixel order.
        let offsets =
            arch::_mm512_setr_epi32(0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45);
        let packed = arch::_mm512_mask_i32gather_epi32(
            arch::_mm512_setzero_si512(),
            VECTOR_LANES,
            offsets,
            source.cast(),
            1,
        );
        let byte_mask = arch::_mm512_set1_epi32(0xff);
        let red = arch::_mm512_and_si512(packed, byte_mask);
        let green = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask);
        let blue = arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask);
        ycbcr_avx512f::convert_lanes(red, green, blue, tables)
    }
}
