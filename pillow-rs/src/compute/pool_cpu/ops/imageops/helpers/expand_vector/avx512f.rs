//! AVX-512F dword fill/copy for exact-mode byte Expand strategies.

#![allow(unsafe_code)] // Capability-gated strategy selection precedes these target-feature kernels.

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::compute::Architecture;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::registry::support::{Backend, OperationId, StrategyGuard, StrategySelection};
use crate::error::PilError;
use crate::pipeline::ExpandMargins;
use crate::raster::{ImageBuffer, Mode, Pixel};

const VECTOR_BYTES: usize = 64;

struct ExpandedRows<'a, P: Pixel> {
    input: &'a ImageBuffer<P, Vec<u8>>,
    border: u32,
    output_height: u32,
    output_stride: usize,
    source_stride: usize,
    channels: u8,
    fill: (u8, u8, u8, u8),
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn expand_buffer<P>(
    input: &ImageBuffer<P, Vec<u8>>,
    border: ExpandMargins,
    channels: u8,
    fill: (u8, u8, u8, u8),
    mode: Mode,
    selection: &StrategySelection,
) -> Result<(ImageBuffer<P, Vec<u8>>, u64, u64), PilError>
where
    P: Pixel<Subpixel = u8>,
{
    let minimum_output_bytes = super::super::expand_strategy::AVX512F_EXPAND_MIN_OUTPUT_BYTES;
    validate_selection(mode, channels, selection)?;
    let border_spec = border;
    let Some(border) = border.uniform_nonnegative() else {
        return Err(PilError::InternalError(
            "AVX-512F Expand received asymmetric or negative margins".into(),
        ));
    };
    if !(1..=4).contains(&channels) || (channels == 3 && border != 0) {
        return Err(PilError::InternalError(
            "AVX-512F Expand received an unsupported byte layout".into(),
        ));
    }

    let (output_width, output_height) = super::super::expand::expanded_dimensions(
        input.width(),
        input.height(),
        border_spec,
        channels,
    )?;
    let source_stride = (input.width() as usize)
        .checked_mul(usize::from(channels))
        .ok_or_else(|| PilError::DimensionError("Expand source stride overflows".into()))?;
    let expected_source_len = source_stride
        .checked_mul(input.height() as usize)
        .ok_or_else(|| PilError::DimensionError("Expand source size overflows".into()))?;
    if input.as_raw().len() != expected_source_len {
        return Err(PilError::InternalError(
            "AVX-512F Expand source did not match its native mode".into(),
        ));
    }
    let output_stride = (output_width as usize)
        .checked_mul(usize::from(channels))
        .ok_or_else(|| PilError::DimensionError("Expand output stride overflows".into()))?;
    let output_len = output_stride
        .checked_mul(output_height as usize)
        .ok_or_else(|| PilError::DimensionError("Expand output size overflows".into()))?;
    if output_len < minimum_output_bytes {
        return Err(PilError::InternalError(
            "Expand AVX-512F output is below its selected size guard".into(),
        ));
    }
    let mut output = try_buffer_with_capacity(output_len)?;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;

    if border == 0 {
        append_copy(
            &mut output,
            input.as_raw(),
            &mut vector_blocks,
            &mut scalar_tail,
        )?;
    } else {
        append_bordered_rows(
            ExpandedRows {
                input,
                border,
                output_height,
                output_stride,
                source_stride,
                channels,
                fill,
            },
            &mut output,
            &mut vector_blocks,
            &mut scalar_tail,
        )?;
    }
    if output.len() != output_len {
        return Err(PilError::InternalError(
            "AVX-512F Expand output shape mismatch".into(),
        ));
    }
    let image = ImageBuffer::from_raw(output_width, output_height, output)
        .ok_or_else(|| PilError::InternalError("Expand output dimensions were invalid".into()))?;
    Ok((image, vector_blocks, scalar_tail))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_selection(
    mode: Mode,
    channels: u8,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    let expected = StrategyGuard::ExpandAvx512F {
        channels,
        minimum_output_bytes: super::super::expand_strategy::AVX512F_EXPAND_MIN_OUTPUT_BYTES,
    };
    let implementation = selection.implementation;
    if selection.requested_backend == Backend::Cpu
        && selection.requested_architecture == Architecture::Avx512F
        && implementation.backend == Backend::Cpu
        && implementation.operation == OperationId::Expand
        && implementation.mode == mode
        && implementation.architecture == Architecture::Avx512F
        && selection.guard == expected
        && selection.selects_available_architecture(Architecture::Avx512F)
    {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "Expand received an ineligible AVX-512F strategy selection".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn append_bordered_rows<P>(
    rows: ExpandedRows<'_, P>,
    output: &mut Vec<u8>,
    vector_blocks: &mut u64,
    scalar_tail: &mut u64,
) -> Result<(), PilError>
where
    P: Pixel<Subpixel = u8>,
{
    let border = rows.border as usize;
    let border_bytes = border
        .checked_mul(usize::from(rows.channels))
        .ok_or_else(|| PilError::DimensionError("Expand border size overflows".into()))?;
    let source_end_y = border
        .checked_add(rows.input.height() as usize)
        .ok_or_else(|| PilError::DimensionError("Expand source rows overflow".into()))?;
    for output_y in 0..rows.output_height as usize {
        if output_y < border || output_y >= source_end_y {
            append_fill(
                output,
                rows.output_stride,
                rows.channels,
                rows.fill,
                vector_blocks,
                scalar_tail,
            )?;
            continue;
        }
        append_fill(
            output,
            border_bytes,
            rows.channels,
            rows.fill,
            vector_blocks,
            scalar_tail,
        )?;
        let source_y = output_y - border;
        let source_start = source_y
            .checked_mul(rows.source_stride)
            .ok_or_else(|| PilError::DimensionError("Expand source row overflows".into()))?;
        let source_end = source_start
            .checked_add(rows.source_stride)
            .ok_or_else(|| PilError::DimensionError("Expand source row overflows".into()))?;
        append_copy(
            output,
            &rows.input.as_raw()[source_start..source_end],
            vector_blocks,
            scalar_tail,
        )?;
        append_fill(
            output,
            border_bytes,
            rows.channels,
            rows.fill,
            vector_blocks,
            scalar_tail,
        )?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn append_fill(
    output: &mut Vec<u8>,
    length: usize,
    channels: u8,
    fill: (u8, u8, u8, u8),
    vector_blocks: &mut u64,
    scalar_tail: &mut u64,
) -> Result<(), PilError> {
    let word = fill_word(channels, fill)?;
    let end = output
        .len()
        .checked_add(length)
        .ok_or_else(|| PilError::DimensionError("Expand output length overflows".into()))?;
    let destination = {
        let spare = output.spare_capacity_mut();
        if spare.len() < length {
            return Err(PilError::InternalError(
                "AVX-512F Expand exceeded its reserved output".into(),
            ));
        }
        spare.as_mut_ptr().cast::<u8>()
    };
    let complete_bytes = length / VECTOR_BYTES * VECTOR_BYTES;
    let blocks = complete_bytes / VECTOR_BYTES;
    // SAFETY: `destination` points at the first spare byte, and the checked
    // spare length covers `length`; the vector prefix and scalar suffix write
    // every byte before `set_len(end)`. The injected strategy selection checked
    // the captured AVX-512F capability before dispatch.
    unsafe {
        fill_blocks(destination, blocks, word);
        for offset in complete_bytes..length {
            destination.add(offset).write(fill_byte(word, offset));
        }
        output.set_len(end);
    }
    *vector_blocks = vector_blocks.saturating_add(blocks as u64);
    *scalar_tail = scalar_tail.saturating_add((length - complete_bytes) as u64);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn append_copy(
    output: &mut Vec<u8>,
    source: &[u8],
    vector_blocks: &mut u64,
    scalar_tail: &mut u64,
) -> Result<(), PilError> {
    let end = output
        .len()
        .checked_add(source.len())
        .ok_or_else(|| PilError::DimensionError("Expand output length overflows".into()))?;
    let destination = {
        let spare = output.spare_capacity_mut();
        if spare.len() < source.len() {
            return Err(PilError::InternalError(
                "AVX-512F Expand exceeded its reserved output".into(),
            ));
        }
        spare.as_mut_ptr().cast::<u8>()
    };
    let complete_bytes = source.len() / VECTOR_BYTES * VECTOR_BYTES;
    let blocks = complete_bytes / VECTOR_BYTES;
    // SAFETY: `source` is a live input slice disjoint from this fresh output;
    // the checked spare length covers it, and the vector prefix plus scalar
    // suffix initialize every byte before `set_len(end)`. The injected strategy
    // selection checked the captured AVX-512F capability before dispatch.
    unsafe {
        copy_blocks(source.as_ptr(), destination, blocks);
        for offset in complete_bytes..source.len() {
            destination.add(offset).write(source[offset]);
        }
        output.set_len(end);
    }
    *vector_blocks = vector_blocks.saturating_add(blocks as u64);
    *scalar_tail = scalar_tail.saturating_add((source.len() - complete_bytes) as u64);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn fill_word(channels: u8, fill: (u8, u8, u8, u8)) -> Result<u32, PilError> {
    let pattern = match channels {
        1 => [fill.0; 4],
        2 => [fill.0, fill.3, fill.0, fill.3],
        4 => [fill.0, fill.1, fill.2, fill.3],
        _ => {
            return Err(PilError::InternalError(
                "AVX-512F Expand cannot fill three-byte pixels".into(),
            ));
        }
    };
    Ok(u32::from_le_bytes(pattern))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn fill_byte(word: u32, offset: usize) -> u8 {
    word.to_le_bytes()[offset % 4]
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// # Safety
/// The caller must have verified AVX-512F support and provide writable storage
/// for at least `blocks * VECTOR_BYTES` bytes at `destination`.
#[target_feature(enable = "avx512f")]
unsafe fn fill_blocks(destination: *mut u8, blocks: usize, word: u32) {
    // SAFETY: the caller's span contract bounds each complete 64-byte store;
    // the target feature is enabled and checked by the safe entry path.
    unsafe {
        let values = arch::_mm512_set1_epi32(word as i32);
        for block in 0..blocks {
            arch::_mm512_storeu_si512(destination.add(block * VECTOR_BYTES).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// # Safety
/// The caller must have verified AVX-512F support, provide readable storage
/// for `blocks * VECTOR_BYTES` source bytes, and writable storage of the same
/// length at `destination`.
#[target_feature(enable = "avx512f")]
unsafe fn copy_blocks(source: *const u8, destination: *mut u8, blocks: usize) {
    // SAFETY: the caller's span contracts bound each complete 64-byte load and
    // store; source and destination are disjoint and AVX-512F was checked.
    unsafe {
        for block in 0..blocks {
            let offset = block * VECTOR_BYTES;
            let values = arch::_mm512_loadu_si512(source.add(offset).cast());
            arch::_mm512_storeu_si512(destination.add(offset).cast(), values);
        }
    }
}
