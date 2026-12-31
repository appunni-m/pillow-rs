//! AVX-512F gathers for native high-depth ExtractBand strategies.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const LANES: [i32; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// Extracts one native u16 band, or fills an opaque band when `channel` is absent.
///
/// # Safety
/// AVX-512F must be available. `source` must contain exactly
/// `output.len() * channels` samples, `channels` must be 2, 3, or 4, and any
/// selected channel must be below `channels`. The sample count must fit signed
/// 32-bit gather indexes, and each gathered dword must fit inside `source`.
/// `source` and `output` must not overlap.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn u16_into(
    source: &[u16],
    output: &mut [u16],
    channels: usize,
    channel: Option<usize>,
) -> (u64, u64) {
    // SAFETY: the caller establishes the documented AVX-512F and exact-slice
    // preconditions for this target-feature implementation.
    unsafe { u16_into_avx512f(source, output, channels, channel) }
}

/// Extracts one raw f32 sample into the ImageF32 byte carrier.
///
/// # Safety
/// AVX-512F must be available. `source.len()` must equal
/// `(output.len() / 4) * channels`, `output.len()` must be divisible by four,
/// `channels` must be 3 or 4, and any selected channel must be below
/// `channels`. Source sample indexes must fit signed 32-bit gather indexes.
/// `source` and `output` must not overlap.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn f32_into(
    source: &[f32],
    output: &mut [u8],
    channels: usize,
    channel: Option<usize>,
) -> (u64, u64) {
    // SAFETY: the caller establishes the documented AVX-512F and exact-slice
    // preconditions for this target-feature implementation.
    unsafe { f32_into_avx512f(source, output, channels, channel) }
}

/// Gathers complete groups of sixteen native u16 samples.
///
/// # Safety
/// AVX-512F must be available and every source/destination access must satisfy
/// the contract of [`u16_into`].
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn u16_into_avx512f(
    source: &[u16],
    output: &mut [u16],
    channels: usize,
    channel: Option<usize>,
) -> (u64, u64) {
    let vector_pixels = output.len() / 16 * 16;
    // Gather addresses are byte-addressed and may be unaligned. Each vector
    // spans an even number of u16 samples, so every paired dword read stays
    // within `source`, including the final gathered sample.
    let source_base = source.as_ptr().cast::<i32>();
    for start in (0..vector_pixels).step_by(16) {
        let packed = if let Some(channel) = channel {
            // SAFETY: the caller guarantees each sample is in `source`, and
            // the final vector group has enough paired samples for each dword.
            unsafe {
                let lanes = arch::_mm512_loadu_si512(LANES.as_ptr().cast());
                let sample_offsets = arch::_mm512_add_epi32(
                    arch::_mm512_mullo_epi32(lanes, arch::_mm512_set1_epi32(channels as i32)),
                    arch::_mm512_set1_epi32((start * channels + channel) as i32),
                );
                let indices = arch::_mm512_srli_epi32::<1>(sample_offsets);
                let shift_lanes = arch::_mm512_slli_epi32::<4>(arch::_mm512_and_si512(
                    sample_offsets,
                    arch::_mm512_set1_epi32(1),
                ));
                let gathered = arch::_mm512_i32gather_epi32(indices, source_base, 4);
                let words = arch::_mm512_and_si512(
                    arch::_mm512_srlv_epi32(gathered, shift_lanes),
                    arch::_mm512_set1_epi32(0xffff),
                );
                arch::_mm512_cvtepi32_epi16(words)
            }
        } else {
            // SAFETY: this constant vector writes sixteen opaque u16 samples.
            arch::_mm512_cvtepi32_epi16(arch::_mm512_set1_epi32(i32::from(u16::MAX)))
        };
        // SAFETY: `output` contains sixteen writable samples at this offset.
        unsafe {
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(start).cast(), packed);
        }
    }
    for (pixel, destination) in output.iter_mut().enumerate().skip(vector_pixels) {
        *destination = channel.map_or(u16::MAX, |index| source[pixel * channels + index]);
    }
    (
        (vector_pixels / 16) as u64,
        (output.len() - vector_pixels) as u64,
    )
}

/// Gathers complete groups of sixteen f32 bit patterns without arithmetic.
///
/// # Safety
/// AVX-512F must be available and every source/destination access must satisfy
/// the contract of [`f32_into`].
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn f32_into_avx512f(
    source: &[f32],
    output: &mut [u8],
    channels: usize,
    channel: Option<usize>,
) -> (u64, u64) {
    let pixels = output.len() / 4;
    let vector_pixels = pixels / 16 * 16;
    let source_base = source.as_ptr().cast::<i32>();
    for start in (0..vector_pixels).step_by(16) {
        let samples = if let Some(channel) = channel {
            // SAFETY: the caller guarantees each gathered native f32 sample is
            // in `source`; gathering its dword preserves its exact bit pattern.
            unsafe {
                let lanes = arch::_mm512_loadu_si512(LANES.as_ptr().cast());
                let indices = arch::_mm512_add_epi32(
                    arch::_mm512_mullo_epi32(lanes, arch::_mm512_set1_epi32(channels as i32)),
                    arch::_mm512_set1_epi32((start * channels + channel) as i32),
                );
                arch::_mm512_i32gather_epi32(indices, source_base, 4)
            }
        } else {
            // SAFETY: this constant vector supplies the mode's opaque 1.0f value.
            arch::_mm512_set1_epi32(1.0_f32.to_bits() as i32)
        };
        // SAFETY: `output` has sixteen writable four-byte pixels at this offset.
        unsafe {
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(start * 4).cast(), samples);
        }
    }
    for pixel in vector_pixels..pixels {
        let bytes = channel
            .map_or(1.0_f32, |index| source[pixel * channels + index])
            .to_le_bytes();
        output[pixel * 4..pixel * 4 + 4].copy_from_slice(&bytes);
    }
    ((vector_pixels / 16) as u64, (pixels - vector_pixels) as u64)
}
