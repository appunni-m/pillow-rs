//! AVX-512F gather kernel for exact native-byte Contrast LUT strategies.

#![allow(unsafe_code)] // The injected AVX-512F architecture selects this kernel.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute<P, const CHANNELS: usize>(
    source: &ImageBuffer<P, Vec<u8>>,
    lookup: &[u8],
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    if !std::is_x86_feature_detected!("avx512f") {
        return Err(PilError::InternalError(
            "Contrast AVX-512F strategy is unavailable on this CPU".into(),
        ));
    }
    let channels = u8::try_from(CHANNELS)
        .map_err(|_| PilError::InternalError("Contrast channel count overflowed".into()))?;
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), channels)?;
    let source_bytes = source.as_raw();
    if !(1..=4).contains(&CHANNELS)
        || source_bytes.len() != dimensions.total_bytes()
        || source_bytes.len() < 16
        || lookup.len() != CHANNELS * 256
    {
        return Err(PilError::InternalError(
            "Contrast AVX-512F received an ineligible native layout".into(),
        ));
    }

    let mut lookup_i32 = [0i32; 4 * 256];
    for (destination, &sample) in lookup_i32.iter_mut().zip(lookup) {
        *destination = i32::from(sample);
    }
    let vector_bytes = source_bytes.len() / 16 * 16;
    let mut output = dimensions.try_alloc_buffer()?;
    for offset in (0..vector_bytes).step_by(16) {
        let phase = offset % CHANNELS;
        let channel_offsets: [i32; 16] =
            std::array::from_fn(|lane| (((phase + lane) % CHANNELS) * 256) as i32);
        // SAFETY: dispatch validates AVX-512F and each vector uses complete 16-byte blocks.
        unsafe {
            apply_block(
                source_bytes.as_ptr().add(offset),
                channel_offsets.as_ptr(),
                lookup_i32.as_ptr(),
                output.as_mut_ptr().add(offset),
            );
        }
    }
    for index in vector_bytes..source_bytes.len() {
        let channel = index % CHANNELS;
        output[index] = lookup[channel * 256 + usize::from(source_bytes[index])];
    }

    crate::compute::record_pipeline_operation_vector_blocks((vector_bytes / 16) as u64);
    crate::compute::record_pipeline_operation_scalar_tail(
        (source_bytes.len() - vector_bytes) as u64,
    );
    crate::compute::record_pipeline_operation_path("avx512f");
    ImageBuffer::from_raw(source.width(), source.height(), output).ok_or_else(|| {
        PilError::InternalError("Contrast AVX-512F output dimensions were invalid".into())
    })
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn apply_block(
    input: *const u8,
    channel_offsets: *const i32,
    lookup: *const i32,
    output: *mut u8,
) {
    // SAFETY: CPU dispatch reaches this leaf only after AVX-512F capability
    // admission. The caller supplies live 16-byte input/output blocks and 16
    // initialized channel offsets. Its 1..=4 channel contract bounds every
    // `channel * 256 + sample` gather index to the initialized 1024-entry LUT.
    unsafe {
        let input = arch::_mm_loadu_si128(input.cast());
        let samples = arch::_mm512_cvtepu8_epi32(input);
        let offsets = arch::_mm512_loadu_si512(channel_offsets.cast());
        let indices = arch::_mm512_add_epi32(samples, offsets);
        let gathered = arch::_mm512_i32gather_epi32(indices, lookup, 4);
        // The LUT values are bytes, so truncating each gathered dword preserves them exactly.
        // VPMOVDB is available with AVX-512F; this compaction does not need AVX-512BW.
        let bytes = arch::_mm512_cvtepi32_epi8(gathered);
        arch::_mm_storeu_si128(output.cast(), bytes);
    }
}
