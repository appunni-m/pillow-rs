//! AVX-512F gather and compact-store kernel for byte LUTs expanding L to RGB.

#![allow(unsafe_code)] // Safe entry validates extents and cached CPU support.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::{Architecture, registry::support::StrategySelection};
use crate::error::PilError;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const PIXELS_PER_BLOCK: usize = 16;
const LUT_ENTRIES: usize = 256;
const LUT_BYTES: usize = LUT_ENTRIES * 3;
const COMPRESS_MASK: u16 = 0x7777;
const FIRST_COMPONENT_MASK: u16 = 0x1111;
const SECOND_COMPONENT_MASK: u16 = 0x2222;
const THIRD_COMPONENT_MASK: u16 = 0x4444;
const GROUP_BASE_INDICES: [i32; PIXELS_PER_BLOCK] =
    [0, 0, 0, 0, 4, 4, 4, 4, 8, 8, 8, 8, 12, 12, 12, 12];

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply(
    source: &[u8],
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<Vec<u8>, PilError> {
    let output_len = source.len().checked_mul(3).ok_or_else(output_size_error)?;
    if lut.len() != LUT_BYTES {
        return Err(invalid_lut_error());
    }
    if !selection.selects_available_architecture(Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "AVX-512F RGB lookup strategy is unavailable on this CPU".into(),
        ));
    }

    let mut output = try_buffer_with_capacity(output_len)?;
    let packed_lut = pack_lut(lut);
    let vector_pixels = source.len() / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    // SAFETY: AVX-512F was checked above; the reserved destination covers
    // `vector_pixels * 3` bytes, and each compact store writes 48 bytes.
    unsafe { map_rgb_blocks(source, &packed_lut, output.as_mut_ptr(), vector_pixels) };
    let vector_bytes = vector_pixels * 3;
    // SAFETY: every byte in the vector prefix was initialized by the complete
    // 16-pixel compact stores; the reserved capacity covers this prefix.
    unsafe { output.set_len(vector_bytes) };
    write_tail(source, lut, &mut output, vector_pixels);
    debug_assert_eq!(output.len(), output_len);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn output_size_error() -> PilError {
    PilError::InternalError("RGB lookup output size overflowed".into())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn invalid_lut_error() -> PilError {
    PilError::InternalError("RGB lookup kernel received an invalid LUT".into())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn pack_lut(lut: &[u8]) -> [u32; LUT_ENTRIES] {
    let mut packed = [0u32; LUT_ENTRIES];
    for (sample, output) in packed.iter_mut().enumerate() {
        *output = u32::from_le_bytes([
            lut[sample],
            lut[LUT_ENTRIES + sample],
            lut[2 * LUT_ENTRIES + sample],
            0,
        ]);
    }
    packed
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn write_tail(source: &[u8], lut: &[u8], output: &mut Vec<u8>, start: usize) {
    for &sample in &source[start..] {
        let index = usize::from(sample);
        output.push(lut[index]);
        output.push(lut[LUT_ENTRIES + index]);
        output.push(lut[2 * LUT_ENTRIES + index]);
    }
}

/// Maps complete 16-sample blocks through a packed RGB lookup table.
///
/// # Safety
/// AVX-512F must be available. `source` must contain at least `pixels`
/// readable bytes, `output` must point to at least `pixels * 3` writable
/// bytes, `lut` must contain 256 initialized `u32` entries, and `pixels` must
/// be a multiple of 16.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn map_rgb_blocks(source: &[u8], lut: &[u32; LUT_ENTRIES], output: *mut u8, pixels: usize) {
    debug_assert_eq!(pixels % PIXELS_PER_BLOCK, 0);
    debug_assert!(pixels <= source.len());
    let group_base = unsafe { arch::_mm512_loadu_si512(GROUP_BASE_INDICES.as_ptr().cast()) };
    let low_byte = arch::_mm512_set1_epi32(0xff);
    let low_word = arch::_mm512_set1_epi32(0xffff);
    let low_three_bytes = arch::_mm512_set1_epi32(0x00ff_ffff);
    let zero = arch::_mm512_setzero_si512();

    for pixel in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: `pixels` is rounded down to complete 16-byte input blocks;
        // each compact store writes exactly the corresponding 48 output bytes.
        unsafe {
            let source_block = arch::_mm_loadu_si128(source.as_ptr().add(pixel).cast());
            let indices = arch::_mm512_cvtepu8_epi32(source_block);
            let colors = arch::_mm512_i32gather_epi32(indices, lut.as_ptr().cast(), 4);
            let component_0 = arch::_mm512_permutexvar_epi32(group_base, colors);
            let group_1 = arch::_mm512_add_epi32(group_base, arch::_mm512_set1_epi32(1));
            let component_1 = arch::_mm512_permutexvar_epi32(group_1, colors);
            let group_2 = arch::_mm512_add_epi32(group_base, arch::_mm512_set1_epi32(2));
            let component_2 = arch::_mm512_permutexvar_epi32(group_2, colors);
            let group_3 = arch::_mm512_add_epi32(group_base, arch::_mm512_set1_epi32(3));
            let component_3 = arch::_mm512_permutexvar_epi32(group_3, colors);
            let packed_0 = arch::_mm512_or_si512(
                component_0,
                arch::_mm512_slli_epi32(arch::_mm512_and_si512(component_1, low_byte), 24),
            );
            let packed_1 = arch::_mm512_or_si512(
                arch::_mm512_srli_epi32(component_1, 8),
                arch::_mm512_slli_epi32(arch::_mm512_and_si512(component_2, low_word), 16),
            );
            let packed_2 = arch::_mm512_or_si512(
                arch::_mm512_srli_epi32(component_2, 16),
                arch::_mm512_slli_epi32(arch::_mm512_and_si512(component_3, low_three_bytes), 8),
            );
            let packed = arch::_mm512_mask_mov_epi32(zero, FIRST_COMPONENT_MASK, packed_0);
            let packed = arch::_mm512_mask_mov_epi32(packed, SECOND_COMPONENT_MASK, packed_1);
            let packed = arch::_mm512_mask_mov_epi32(packed, THIRD_COMPONENT_MASK, packed_2);
            arch::_mm512_mask_compressstoreu_epi32(
                output.add(pixel * 3).cast(),
                COMPRESS_MASK,
                packed,
            );
        }
    }
}
