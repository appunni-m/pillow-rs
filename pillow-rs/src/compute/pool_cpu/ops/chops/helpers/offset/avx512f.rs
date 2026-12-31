//! AVX-512F block copies for native Chops Offset rows.

#![allow(unsafe_code)] // The safe entry validates storage and the selected CPU strategy.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::pool_cpu::ops::chops::helpers::strategy;
use crate::compute::registry::support::StrategyGuard;
use crate::error::PilError;
use crate::raster::Mode;
use crate::raster::buffer::ImageBuffer;
use crate::raster::color::Luma;
use crate::raster::traits::Pixel;

#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;

const BLOCK_BYTES: usize = 64;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute_bytes<P>(
    image: &ImageBuffer<P, Vec<u8>>,
    xoffset: i32,
    yoffset: i32,
    mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    let channels = P::CHANNEL_COUNT;
    strategy::require_avx512f_offset_selection(
        selection,
        mode,
        StrategyGuard::ChopsOffsetAvx512FBytes { channels },
    )?;
    let (width, height) = image.dimensions();
    let dimensions = CheckedDims::new_allow_empty(width, height, channels)
        .map_err(|_| super::byte::offset_layout_error())?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(super::byte::offset_layout_error());
    }
    if width == 0 || height == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return image.try_clone_owned();
    }

    let width_usize = usize::try_from(width).map_err(|_| super::byte::offset_layout_error())?;
    let height_usize = usize::try_from(height).map_err(|_| super::byte::offset_layout_error())?;
    let channels_usize = usize::from(channels);
    let row_bytes = width_usize
        .checked_mul(channels_usize)
        .ok_or_else(super::byte::offset_layout_error)?;
    let total_bytes = dimensions.total_bytes();
    let xshift = usize::try_from((-i64::from(xoffset)).rem_euclid(i64::from(width)))
        .map_err(|_| super::byte::offset_layout_error())?;
    let yshift = usize::try_from((-i64::from(yoffset)).rem_euclid(i64::from(height)))
        .map_err(|_| super::byte::offset_layout_error())?;
    let shift_bytes = xshift
        .checked_mul(channels_usize)
        .ok_or_else(super::byte::offset_layout_error)?;
    let mut output = try_filled_buffer(total_bytes, 0u8)?;
    let (vector_blocks, scalar_bytes) = copy_rows_avx512f(
        image.as_raw(),
        &mut output,
        row_bytes,
        height_usize,
        shift_bytes,
        yshift,
    );

    let mut result = ImageBuffer::from_raw(width, height, output)
        .ok_or_else(super::byte::offset_layout_error)?;
    if !result.remap_hidden_pixel_lanes_from(image, |index| {
        let output_x = index % width_usize;
        let output_y = index / width_usize;
        let source_x = wrapped_index(output_x, xshift, width_usize);
        let source_y = wrapped_index(output_y, yshift, height_usize);
        source_y * width_usize + source_x
    })? {
        return Err(super::byte::offset_layout_error());
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_bytes);
    Ok(result)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute_i16(
    image: &ImageBuffer<Luma<u16>, Vec<u16>>,
    xoffset: i32,
    yoffset: i32,
    mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<Luma<u16>, Vec<u16>>, PilError> {
    execute_samples_with_error(
        image,
        xoffset,
        yoffset,
        mode,
        selection,
        StrategyGuard::ChopsOffsetAvx512FI16,
        super::luma16::offset_luma16_error,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute_samples<P, T>(
    image: &ImageBuffer<P, Vec<T>>,
    xoffset: i32,
    yoffset: i32,
    mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
    guard: StrategyGuard,
) -> Result<ImageBuffer<P, Vec<T>>, PilError>
where
    P: Pixel<Subpixel = T>,
    T: bytemuck::Pod + Default,
{
    execute_samples_with_error(
        image,
        xoffset,
        yoffset,
        mode,
        selection,
        guard,
        super::byte::offset_layout_error,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn execute_samples_with_error<P, T, E>(
    image: &ImageBuffer<P, Vec<T>>,
    xoffset: i32,
    yoffset: i32,
    mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
    guard: StrategyGuard,
    layout_error: E,
) -> Result<ImageBuffer<P, Vec<T>>, PilError>
where
    P: Pixel<Subpixel = T>,
    T: bytemuck::Pod + Default,
    E: Fn() -> PilError,
{
    let (width, height) = image.dimensions();
    let pixel_bytes = usize::from(P::CHANNEL_COUNT)
        .checked_mul(std::mem::size_of::<T>())
        .ok_or_else(&layout_error)?;
    let channels = u8::try_from(pixel_bytes).map_err(|_| layout_error())?;
    if pixel_bytes == 0 || !valid_offset_guard(guard, channels) {
        return Err(layout_error());
    }
    strategy::require_avx512f_offset_selection(selection, mode, guard)?;
    let dimensions =
        CheckedDims::new_allow_empty(width, height, channels).map_err(|_| layout_error())?;
    if image.as_raw().len() != dimensions.total_pixels() {
        return Err(layout_error());
    }
    if width == 0 || height == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return image.try_clone_owned();
    }

    let width_usize = usize::try_from(width).map_err(|_| layout_error())?;
    let height_usize = usize::try_from(height).map_err(|_| layout_error())?;
    let row_bytes = width_usize
        .checked_mul(pixel_bytes)
        .ok_or_else(&layout_error)?;
    let total_bytes = dimensions.total_bytes();
    let sample_bytes = image
        .as_raw()
        .len()
        .checked_mul(std::mem::size_of::<T>())
        .ok_or_else(&layout_error)?;
    if sample_bytes != total_bytes {
        return Err(layout_error());
    }
    let xshift = usize::try_from((-i64::from(xoffset)).rem_euclid(i64::from(width)))
        .map_err(|_| layout_error())?;
    let yshift = usize::try_from((-i64::from(yoffset)).rem_euclid(i64::from(height)))
        .map_err(|_| layout_error())?;
    let shift_bytes = xshift.checked_mul(pixel_bytes).ok_or_else(&layout_error)?;
    let mut output = try_filled_buffer(dimensions.total_pixels(), T::default())?;
    let source_bytes = bytemuck::cast_slice(image.as_raw());
    let output_bytes = bytemuck::cast_slice_mut(&mut output);
    let (vector_blocks, scalar_bytes) = copy_rows_avx512f(
        source_bytes,
        output_bytes,
        row_bytes,
        height_usize,
        shift_bytes,
        yshift,
    );
    let result = ImageBuffer::from_vec(width, height, output).ok_or_else(&layout_error)?;
    record_output(vector_blocks, scalar_bytes);
    Ok(result)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn valid_offset_guard(guard: StrategyGuard, channels: u8) -> bool {
    match guard {
        StrategyGuard::ChopsOffsetAvx512FBytes { channels: guarded } => guarded == channels,
        StrategyGuard::ChopsOffsetAvx512FI16 => channels == 2,
        _ => false,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn record_output(vector_blocks: u64, scalar_bytes: u64) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_bytes);
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn wrapped_index(index: usize, shift: usize, length: usize) -> usize {
    if index >= length - shift {
        index - (length - shift)
    } else {
        index + shift
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn copy_rotated_tail(source: &[u8], destination: &mut [u8], source_start: usize) {
    let first = destination.len().min(source.len() - source_start);
    destination[..first].copy_from_slice(&source[source_start..source_start + first]);
    let remainder = destination.len() - first;
    if remainder != 0 {
        destination[first..].copy_from_slice(&source[..remainder]);
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn copy_rows_avx512f(
    source: &[u8],
    output: &mut [u8],
    row_bytes: usize,
    height: usize,
    shift_bytes: usize,
    yshift: usize,
) -> (u64, u64) {
    debug_assert_eq!(source.len(), output.len());
    debug_assert_eq!(row_bytes.checked_mul(height), Some(source.len()));
    debug_assert!(row_bytes >= BLOCK_BYTES);
    // SAFETY: the entry points establish exact checked row extents and the
    // support guard admits a complete 64-byte row block. The target-feature
    // leaf uses unaligned loads/stores only when all 64 bytes remain inside
    // their respective row slices; all wrapped and short tails use safe slice
    // copies. The separate input and output allocations cannot alias.
    unsafe { copy_rows_target_feature(source, output, row_bytes, height, shift_bytes, yshift) }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn copy_rows_target_feature(
    source: &[u8],
    output: &mut [u8],
    row_bytes: usize,
    height: usize,
    shift_bytes: usize,
    yshift: usize,
) -> (u64, u64) {
    let mut vector_blocks = 0u64;
    let mut scalar_bytes = 0u64;
    for output_y in 0..height {
        let source_y = wrapped_index(output_y, yshift, height);
        let source_row_start = source_y * row_bytes;
        let output_row_start = output_y * row_bytes;
        let source_row = &source[source_row_start..source_row_start + row_bytes];
        let output_row = &mut output[output_row_start..output_row_start + row_bytes];
        let mut output_start = 0usize;
        while row_bytes - output_start >= BLOCK_BYTES {
            let source_start = wrapped_index(output_start, shift_bytes, row_bytes);
            if row_bytes - source_start >= BLOCK_BYTES {
                // SAFETY: both checked row slices contain the full 64-byte
                // range, and AVX-512F loadu/storeu permit unaligned pointers.
                let block = unsafe {
                    arch::_mm512_loadu_si512(source_row.as_ptr().add(source_start).cast())
                };
                unsafe {
                    arch::_mm512_storeu_si512(
                        output_row.as_mut_ptr().add(output_start).cast(),
                        block,
                    )
                };
                vector_blocks = vector_blocks.saturating_add(1);
            } else {
                copy_rotated_tail(
                    source_row,
                    &mut output_row[output_start..output_start + BLOCK_BYTES],
                    source_start,
                );
                scalar_bytes = scalar_bytes.saturating_add(BLOCK_BYTES as u64);
            }
            output_start += BLOCK_BYTES;
        }
        if output_start < row_bytes {
            let source_start = wrapped_index(output_start, shift_bytes, row_bytes);
            let tail_len = row_bytes - output_start;
            copy_rotated_tail(source_row, &mut output_row[output_start..], source_start);
            scalar_bytes = scalar_bytes.saturating_add(tail_len as u64);
        }
    }
    (vector_blocks, scalar_bytes)
}
