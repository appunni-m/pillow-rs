//! AVX-512F projection for native pixels made of complete 32-bit words.

#![allow(unsafe_code)] // The selected strategy carries the captured AVX-512F capability.

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::{EncodableLayout, Mode};

use super::projection::ProjectionOutput;

const VECTOR_BYTES: usize = 64;
const WORD_BYTES: usize = 4;

// TODO(pillow-rs#3ptb): freeze AVX-512F block, partial-pixel tail, and row-width
// fallback receipts for every mode, including repeated tail-column vertical projection.
// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute<S: EncodableLayout + ?Sized>(
    samples: &S,
    width: u32,
    height: u32,
    mode: Mode,
    bytes_per_pixel: usize,
    selection: &StrategySelection,
) -> Result<ProjectionOutput, PilError> {
    let bytes = samples.as_bytes();
    let (row_bytes, expected_bytes) =
        validate(bytes.len(), width, height, mode, bytes_per_pixel, selection)?;

    let width = width as usize;
    let height = height as usize;
    let bytes = &bytes[..expected_bytes];
    let mut horizontal = try_filled_buffer(width, 0u32)?;
    let mut vertical = try_filled_buffer(height, 0u32)?;
    let mut covered_columns = 0usize;
    let mut all_columns_covered = width == 0;
    let (mut vector_blocks, mut scalar_tail) = (0u64, 0u64);

    for y in 0..height {
        let row = &bytes[y * row_bytes..(y + 1) * row_bytes];
        let nonzero = scan_row(
            row,
            width,
            bytes_per_pixel,
            &mut horizontal,
            &mut covered_columns,
            &mut all_columns_covered,
            &mut vector_blocks,
            &mut scalar_tail,
        );
        vertical[y] = u32::from(nonzero);
    }

    Ok(ProjectionOutput::vector(
        (horizontal, vertical),
        vector_blocks,
        scalar_tail,
    ))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn validate(
    storage_len: usize,
    width: u32,
    height: u32,
    mode: Mode,
    bytes_per_pixel: usize,
    selection: &StrategySelection,
) -> Result<(usize, usize), PilError> {
    if bytes_per_pixel == 0
        || bytes_per_pixel > u8::MAX as usize
        || bytes_per_pixel % WORD_BYTES != 0
    {
        return Err(PilError::InternalError(
            "GetProjection AVX-512F requires pixels aligned to 32-bit words".into(),
        ));
    }
    let Some(row_bytes) = (width as usize).checked_mul(bytes_per_pixel) else {
        return Err(PilError::InternalError(
            "GetProjection AVX-512F pixel row size overflowed".into(),
        ));
    };
    let Some(expected_bytes) = row_bytes.checked_mul(height as usize) else {
        return Err(PilError::InternalError(
            "GetProjection AVX-512F image size overflowed".into(),
        ));
    };
    let implementation = selection.implementation;
    let expected_guard = StrategyGuard::GetProjectionVectorRow {
        bytes_per_pixel: bytes_per_pixel as u8,
        minimum_row_bytes: VECTOR_BYTES as u8,
    };
    if !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::GetProjection
        || implementation.mode != mode
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != expected_guard
        || row_bytes < VECTOR_BYTES
        || height == 0
        || storage_len < expected_bytes
    {
        return Err(PilError::InternalError(
            "GetProjection AVX-512F received an ineligible strategy request".into(),
        ));
    }
    Ok((row_bytes, expected_bytes))
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn scan_row(
    row: &[u8],
    width: usize,
    bytes_per_pixel: usize,
    horizontal: &mut [u32],
    covered_columns: &mut usize,
    all_columns_covered: &mut bool,
    vector_blocks: &mut u64,
    scalar_tail: &mut u64,
) -> bool {
    let vector_bytes = row.len() / VECTOR_BYTES * VECTOR_BYTES;
    if *all_columns_covered {
        let mut nonzero = false;
        for block in row[..vector_bytes].chunks_exact(VECTOR_BYTES) {
            *vector_blocks = (*vector_blocks).saturating_add(1);
            // SAFETY: `execute` checked the captured AVX-512F capability.
            // `chunks_exact` supplies a complete 64-byte block.
            if unsafe { nonzero_words(block) } != 0 {
                nonzero = true;
                break;
            }
        }
        return nonzero
            || scan_vertical_tail(row, vector_bytes, width, bytes_per_pixel, scalar_tail);
    }

    let mut row_nonzero = false;
    for (block_index, block) in row[..vector_bytes].chunks_exact(VECTOR_BYTES).enumerate() {
        *vector_blocks = (*vector_blocks).saturating_add(1);
        // SAFETY: `execute` checked the captured AVX-512F capability.
        // `chunks_exact` supplies a complete 64-byte block.
        let mut lanes = unsafe { nonzero_words(block) };
        while lanes != 0 {
            let lane = lanes.trailing_zeros() as usize;
            let pixel = (block_index * VECTOR_BYTES + lane * WORD_BYTES) / bytes_per_pixel;
            if pixel < width {
                mark_column(
                    pixel,
                    horizontal,
                    covered_columns,
                    all_columns_covered,
                    width,
                );
                row_nonzero = true;
                if *all_columns_covered {
                    return true;
                }
            }
            lanes &= lanes - 1;
        }
    }

    scan_axis_tail(
        row,
        vector_bytes,
        width,
        bytes_per_pixel,
        horizontal,
        covered_columns,
        all_columns_covered,
        scalar_tail,
        row_nonzero,
    )
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn scan_axis_tail(
    row: &[u8],
    vector_bytes: usize,
    width: usize,
    bytes_per_pixel: usize,
    horizontal: &mut [u32],
    covered_columns: &mut usize,
    all_columns_covered: &mut bool,
    scalar_tail: &mut u64,
    mut row_nonzero: bool,
) -> bool {
    let first_pixel = vector_bytes / bytes_per_pixel;
    for pixel in first_pixel..width {
        if horizontal[pixel] != 0 && row_nonzero {
            continue;
        }
        *scalar_tail = (*scalar_tail).saturating_add(1);
        let start = pixel * bytes_per_pixel;
        if row[start..start + bytes_per_pixel]
            .iter()
            .all(|sample| *sample == 0)
        {
            continue;
        }
        row_nonzero = true;
        if horizontal[pixel] == 0 {
            mark_column(
                pixel,
                horizontal,
                covered_columns,
                all_columns_covered,
                width,
            );
            if *all_columns_covered {
                return true;
            }
        }
    }
    row_nonzero
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn scan_vertical_tail(
    row: &[u8],
    vector_bytes: usize,
    width: usize,
    bytes_per_pixel: usize,
    scalar_tail: &mut u64,
) -> bool {
    let first_pixel = vector_bytes / bytes_per_pixel;
    for pixel in first_pixel..width {
        *scalar_tail = (*scalar_tail).saturating_add(1);
        let start = pixel * bytes_per_pixel;
        if row[start..start + bytes_per_pixel]
            .iter()
            .any(|sample| *sample != 0)
        {
            return true;
        }
    }
    false
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn mark_column(
    pixel: usize,
    horizontal: &mut [u32],
    covered_columns: &mut usize,
    all_columns_covered: &mut bool,
    width: usize,
) {
    if horizontal[pixel] == 0 {
        horizontal[pixel] = 1;
        *covered_columns += 1;
        *all_columns_covered = *covered_columns == width;
    }
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
#[cfg(target_arch = "x86")]
#[target_feature(enable = "avx512f")]
unsafe fn nonzero_words(block: &[u8]) -> u16 {
    use core::arch::x86 as arch;

    // This is a raw-bit predicate, matching Default's I/F stored-word rule:
    // an F negative-zero word remains nonzero in GetProjection.
    // SAFETY: the caller passes a complete 64-byte block.
    unsafe {
        let words = arch::_mm512_loadu_si512(block.as_ptr().cast());
        arch::_mm512_cmpneq_epi32_mask(words, arch::_mm512_setzero_si512())
    }
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn nonzero_words(block: &[u8]) -> u16 {
    use core::arch::x86_64 as arch;

    // Keep the raw-bit rule shared with Default; do not reinterpret F lanes.
    // SAFETY: the caller passes a complete 64-byte block.
    unsafe {
        let words = arch::_mm512_loadu_si512(block.as_ptr().cast());
        arch::_mm512_cmpneq_epi32_mask(words, arch::_mm512_setzero_si512())
    }
}

macro_rules! declare_projection_adapter {
    ($mode:ident, $image_type:ty, $bytes_per_pixel:expr $(,)?) => {
        // VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
        pub(crate) fn execute(
            image: &$image_type,
            selection: &$crate::compute::registry::support::StrategySelection,
        ) -> Result<
            $crate::compute::pool_cpu::ops::analysis::helpers::projection::ProjectionOutput,
            $crate::error::PilError,
        > {
            $crate::compute::pool_cpu::ops::analysis::helpers::projection_avx512f::execute(
                image.as_raw().as_slice(),
                image.width(),
                image.height(),
                $crate::raster::Mode::$mode,
                $bytes_per_pixel,
                selection,
            )
        }
    };
}

pub(crate) use declare_projection_adapter;
