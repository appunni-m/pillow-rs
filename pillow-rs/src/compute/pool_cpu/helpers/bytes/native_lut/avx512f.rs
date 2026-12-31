//! AVX-512F gather and byte-compaction for interleaved native-byte LUTs.

#![allow(unsafe_code)] // Exact strategy and cached CPU checks guard the target-feature leaf.

use crate::compute::Architecture;
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn apply(
    source: &[u8],
    lookup: &[u8],
    channels: usize,
    selection: &StrategySelection,
) -> Result<Vec<u8>, PilError> {
    validate(source.len(), lookup.len(), channels)?;
    require_avx512f(selection)?;
    let mut output = try_filled_buffer(source.len(), 0u8)?;
    let mut lookup_i32 = [0i32; 4 * 256];
    widen_lookup(lookup, &mut lookup_i32);
    let (blocks, tail) = apply_out_of_place(source, &mut output, &lookup_i32, channels);
    record(blocks, tail);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn apply_in_place(
    bytes: &mut [u8],
    lookup: &[u8],
    channels: usize,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    validate(bytes.len(), lookup.len(), channels)?;
    require_avx512f(selection)?;
    let mut lookup_i32 = [0i32; 4 * 256];
    widen_lookup(lookup, &mut lookup_i32);
    let (blocks, tail) = apply_in_place_blocks(bytes, &lookup_i32, channels);
    record(blocks, tail);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn validate(source_len: usize, lookup_len: usize, channels: usize) -> Result<(), PilError> {
    if !(1..=4).contains(&channels) || lookup_len != channels * 256 || source_len % channels != 0 {
        return Err(PilError::InternalError(
            "AVX-512F LUT received an invalid native-byte layout".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn widen_lookup(lookup: &[u8], widened: &mut [i32; 4 * 256]) {
    for (destination, &sample) in widened.iter_mut().zip(lookup) {
        *destination = i32::from(sample);
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn require_avx512f(selection: &StrategySelection) -> Result<(), PilError> {
    if !selection.selects_available_architecture(Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "AVX-512F LUT strategy is unavailable on this CPU".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn apply_out_of_place(
    source: &[u8],
    output: &mut [u8],
    lookup: &[i32],
    channels: usize,
) -> (u64, u64) {
    let vector_bytes = source.len() / 16 * 16;
    for offset in (0..vector_bytes).step_by(16) {
        let channel_offsets = channel_offsets(offset, channels);
        // SAFETY: each range covers one complete 16-byte input and output block;
        // the widened LUT has exactly `channels * 256` initialized entries.
        unsafe {
            apply_block(
                source.as_ptr().add(offset),
                channel_offsets.as_ptr(),
                lookup.as_ptr(),
                output.as_mut_ptr().add(offset),
            );
        }
    }
    apply_scalar_tail(source, output, vector_bytes, lookup, channels);
    (
        (vector_bytes / 16) as u64,
        (source.len() - vector_bytes) as u64,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn apply_in_place_blocks(bytes: &mut [u8], lookup: &[i32], channels: usize) -> (u64, u64) {
    let vector_bytes = bytes.len() / 16 * 16;
    for offset in (0..vector_bytes).step_by(16) {
        let channel_offsets = channel_offsets(offset, channels);
        let block = bytes.as_mut_ptr().wrapping_add(offset);
        // SAFETY: the complete 16-byte block is loaded before it is stored back;
        // the target feature and initialized lookup are validated by the caller.
        unsafe {
            apply_block(block, channel_offsets.as_ptr(), lookup.as_ptr(), block);
        }
    }
    for index in vector_bytes..bytes.len() {
        let channel = index % channels;
        bytes[index] = lookup[channel * 256 + usize::from(bytes[index])] as u8;
    }
    (
        (vector_bytes / 16) as u64,
        (bytes.len() - vector_bytes) as u64,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn channel_offsets(offset: usize, channels: usize) -> [i32; 16] {
    let phase = offset % channels;
    std::array::from_fn(|lane| (((phase + lane) % channels) * 256) as i32)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn apply_scalar_tail(
    source: &[u8],
    output: &mut [u8],
    vector_bytes: usize,
    lookup: &[i32],
    channels: usize,
) {
    for index in vector_bytes..source.len() {
        let channel = index % channels;
        output[index] = lookup[channel * 256 + usize::from(source[index])] as u8;
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn record(blocks: u64, tail: u64) {
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail(tail);
    crate::compute::record_pipeline_operation_path("avx512f");
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
/// # Safety
/// AVX-512F must be available. `input` and `output` must each address a complete
/// 16-byte block; they may be identical, but distinct spans must not overlap.
/// `channel_offsets` must address sixteen initialized `i32` values. For every
/// input byte and channel offset, `lookup` must address that initialized entry.
#[target_feature(enable = "avx512f")]
unsafe fn apply_block(
    input: *const u8,
    channel_offsets: *const i32,
    lookup: *const i32,
    output: *mut u8,
) {
    // SAFETY: caller provides valid complete blocks, initialized offsets and LUT,
    // and reaches this leaf only when the selected AVX-512F capability is present.
    unsafe {
        let input = arch::_mm_loadu_si128(input.cast());
        let samples = arch::_mm512_cvtepu8_epi32(input);
        let offsets = arch::_mm512_loadu_si512(channel_offsets.cast());
        let indices = arch::_mm512_add_epi32(samples, offsets);
        let gathered = arch::_mm512_i32gather_epi32(indices, lookup, 4);
        // AVX-512F VPMOVDB compacts the exact byte-valued LUT results.
        let bytes = arch::_mm512_cvtepi32_epi8(gathered);
        arch::_mm_storeu_si128(output.cast(), bytes);
    }
}
