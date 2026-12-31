//! Full-block native-byte spans using AVX-512F dword stores.

#![allow(unsafe_code)] // The injected strategy token establishes AVX-512F host support.

use crate::compute::pool_cpu::ops::draw::helpers::simd::Avx512FToken;
use crate::compute::pool_cpu::ops::draw::helpers::simd::draw_line_source_byte;
use crate::error::PilError;

const VECTOR_BYTES: usize = 64;

// VERIFY: source=reviewed@2026-12-12; allocation=none; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn draw_span(
    output: &mut [u8],
    image_width: u32,
    image_height: u32,
    x0: i64,
    x1: i64,
    y: i64,
    channels: usize,
    fill: (u8, u8, u8, u8),
    alpha_blend_rgb: bool,
    _token: Avx512FToken,
) -> Result<(u64, u64), PilError> {
    if y < 0
        || y >= i64::from(image_height)
        || image_width == 0
        || x1 < 0
        || x0 >= i64::from(image_width)
    {
        return Ok((0, 0));
    }
    if alpha_blend_rgb || !(1..=4).contains(&channels) {
        return Err(PilError::InternalError(
            "Draw AVX-512F span received an unsupported byte layout".into(),
        ));
    }
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD draw row stride overflow".into()))?;
    let row_start = usize::try_from(y)
        .ok()
        .and_then(|row| row.checked_mul(row_bytes))
        .ok_or_else(|| PilError::InternalError("SIMD draw row offset overflow".into()))?;
    let row_end = row_start
        .checked_add(row_bytes)
        .ok_or_else(|| PilError::InternalError("SIMD draw row end overflow".into()))?;
    let row = output
        .get_mut(row_start..row_end)
        .ok_or_else(|| PilError::InternalError("SIMD draw row buffer shape mismatch".into()))?;
    if row.len() < VECTOR_BYTES {
        return Err(PilError::InternalError(
            "Draw AVX-512F row is shorter than one vector block".into(),
        ));
    }
    let start_pixel = x0.max(0) as usize;
    let end_pixel = x1.min(i64::from(image_width) - 1) as usize;
    if start_pixel > end_pixel {
        return Ok((0, 0));
    }
    let target_start = start_pixel
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD draw span start overflow".into()))?;
    let target_end = end_pixel
        .checked_add(1)
        .and_then(|pixel| pixel.checked_mul(channels))
        .ok_or_else(|| PilError::InternalError("SIMD draw span end overflow".into()))?;

    let vector_start = target_start
        .checked_add(VECTOR_BYTES - 1)
        .ok_or_else(|| PilError::InternalError("SIMD draw span alignment overflow".into()))?
        / VECTOR_BYTES
        * VECTOR_BYTES;
    let vector_end = target_end / VECTOR_BYTES * VECTOR_BYTES;
    if vector_start >= vector_end {
        return draw_masked_span(row, target_start, target_end, fill, channels, _token);
    }
    let scalar_tail = fill_scalar_range(row, target_start, vector_start, fill, channels)
        .saturating_add(fill_scalar_range(
            row, vector_end, target_end, fill, channels,
        ));
    let mut vector_blocks = 0u64;
    let mut block_start = vector_start;
    while block_start < vector_end {
        let words = fill_words(fill, channels, block_start);
        // SAFETY: `_token` can only be made from a prepared Draw selection
        // that admitted AVX-512F on this host. Each block is fully inside the
        // clipped target span and contains exactly 64 initialized bytes.
        unsafe { store_block(&mut row[block_start..block_start + VECTOR_BYTES], &words) };
        vector_blocks = vector_blocks.saturating_add(1);
        block_start += VECTOR_BYTES;
    }
    Ok((vector_blocks, scalar_tail))
}

// VERIFY: source=reviewed@2026-12-12; allocation=stack-only; parity=pending; benchmark=pending
fn draw_masked_span(
    row: &mut [u8],
    target_start: usize,
    target_end: usize,
    fill: (u8, u8, u8, u8),
    channels: usize,
    _token: Avx512FToken,
) -> Result<(u64, u64), PilError> {
    let mut next = target_start;
    let mut vector_blocks = 0u64;
    while next < target_end {
        let block_start = next.min(row.len() - VECTOR_BYTES);
        let block_end = block_start + VECTOR_BYTES;
        let (masks, values) = masked_words(block_start, next, target_end, fill, channels);
        // SAFETY: `_token` carries the prepared AVX-512F host proof. The
        // selected block is a 64-byte slice inside this row.
        unsafe { mask_store_block(&mut row[block_start..block_end], &masks, &values) };
        vector_blocks = vector_blocks.saturating_add(1);
        next = block_end.min(target_end);
    }
    Ok((vector_blocks, 0))
}

// VERIFY: source=reviewed@2026-12-12; allocation=stack-only; parity=pending; benchmark=pending
fn masked_words(
    block_start: usize,
    next: usize,
    target_end: usize,
    fill: (u8, u8, u8, u8),
    channels: usize,
) -> ([u32; 16], [u32; 16]) {
    let mut masks = [0u32; 16];
    let mut values = [0u32; 16];
    for lane in 0..16 {
        let lane_start = block_start + lane * 4;
        for byte_lane in 0..4 {
            let byte_index = lane_start + byte_lane;
            if next <= byte_index && byte_index < target_end {
                masks[lane] |= 0xff << (byte_lane * 8);
                values[lane] |=
                    u32::from(draw_line_source_byte(fill, channels, byte_index)) << (byte_lane * 8);
            }
        }
    }
    (masks, values)
}

// VERIFY: source=reviewed@2026-12-12; allocation=none; parity=pending; benchmark=pending
fn fill_scalar_range(
    row: &mut [u8],
    start: usize,
    end: usize,
    fill: (u8, u8, u8, u8),
    channels: usize,
) -> u64 {
    for byte in start..end {
        row[byte] = draw_line_source_byte(fill, channels, byte);
    }
    u64::try_from(end - start).unwrap_or(u64::MAX)
}

// VERIFY: source=reviewed@2026-12-12; allocation=stack-only; parity=pending; benchmark=pending
fn fill_words(fill: (u8, u8, u8, u8), channels: usize, block_start: usize) -> [u32; 16] {
    match channels {
        1 => [u32::from_le_bytes([fill.0; 4]); 16],
        2 => [u32::from_le_bytes([fill.0, fill.3, fill.0, fill.3]); 16],
        3 => {
            let patterns = [
                u32::from_le_bytes([fill.0, fill.1, fill.2, fill.0]),
                u32::from_le_bytes([fill.1, fill.2, fill.0, fill.1]),
                u32::from_le_bytes([fill.2, fill.0, fill.1, fill.2]),
            ];
            let phase = block_start % 3;
            std::array::from_fn(|lane| patterns[(phase + lane) % 3])
        }
        4 => [u32::from_le_bytes([fill.0, fill.1, fill.2, fill.3]); 16],
        _ => unreachable!("AVX-512F Draw channels were checked before packing"),
    }
}

// VERIFY: source=reviewed@2026-12-12; allocation=none; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
unsafe fn store_block(block: &mut [u8], values: &[u32; 16]) {
    #[cfg(target_arch = "x86")]
    use std::arch::x86 as x86_arch;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64 as x86_arch;

    // SAFETY: the caller supplies a 64-byte block and initialized dword values;
    // this function is entered only with AVX-512F support.
    unsafe {
        let block_pointer = block.as_mut_ptr().cast::<x86_arch::__m512i>();
        let values = x86_arch::_mm512_loadu_si512(values.as_ptr().cast());
        x86_arch::_mm512_storeu_si512(block_pointer, values);
    }
}

// VERIFY: source=reviewed@2026-12-12; allocation=none; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
unsafe fn mask_store_block(block: &mut [u8], masks: &[u32; 16], values: &[u32; 16]) {
    #[cfg(target_arch = "x86")]
    use std::arch::x86 as x86_arch;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64 as x86_arch;

    // SAFETY: the caller supplies a 64-byte row slice and initialized 16-dword
    // mask/value arrays; this function is entered only with AVX-512F support.
    unsafe {
        let block_pointer = block.as_mut_ptr().cast::<x86_arch::__m512i>();
        let masks = x86_arch::_mm512_loadu_si512(masks.as_ptr().cast());
        let values = x86_arch::_mm512_loadu_si512(values.as_ptr().cast());
        let current = x86_arch::_mm512_loadu_si512(block_pointer);
        let output = x86_arch::_mm512_or_si512(
            x86_arch::_mm512_and_si512(values, masks),
            x86_arch::_mm512_andnot_si512(masks, current),
        );
        x86_arch::_mm512_storeu_si512(block_pointer, output);
    }
}

// VERIFY: source=reviewed@2026-12-12; allocation=none; parity=pending; benchmark=pending
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
unsafe fn store_block(_block: &mut [u8], _values: &[u32; 16]) {
    unreachable!("AVX-512F Draw kernels are compiled only for x86 targets");
}

// VERIFY: source=reviewed@2026-12-12; allocation=none; parity=pending; benchmark=pending
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
unsafe fn mask_store_block(_block: &mut [u8], _masks: &[u32; 16], _values: &[u32; 16]) {
    unreachable!("AVX-512F Draw kernels are compiled only for x86 targets");
}
