//! AVX-512F packing of three 16-lane channels into one RGB24 block.

#![allow(
    unsafe_code,
    reason = "intrinsics are called from guarded AVX-512F leaves"
)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

#[derive(Clone, Copy)]
struct PackingChunk {
    red_green_indices: [i32; 16],
    blue_indices: [i32; 16],
    blue_mask: u16,
}

const EMPTY_CHUNK: PackingChunk = PackingChunk {
    red_green_indices: [0; 16],
    blue_indices: [0; 16],
    blue_mask: 0,
};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
const fn build_packing_chunks() -> [PackingChunk; 3] {
    let mut chunks = [EMPTY_CHUNK; 3];
    let mut chunk = 0;
    while chunk < chunks.len() {
        let mut lane = 0;
        while lane < 16 {
            let output_byte = chunk * 16 + lane;
            let pixel = (output_byte / 3) as i32;
            match output_byte % 3 {
                0 => chunks[chunk].red_green_indices[lane] = pixel,
                1 => chunks[chunk].red_green_indices[lane] = 16 + pixel,
                _ => {
                    chunks[chunk].blue_indices[lane] = pixel;
                    chunks[chunk].blue_mask |= 1 << lane;
                }
            }
            lane += 1;
        }
        chunk += 1;
    }
    chunks
}

static PACKING_CHUNKS: [PackingChunk; 3] = build_packing_chunks();

/// Packs sixteen RGB pixels from three dword channel vectors into 48 bytes.
///
/// # Safety
/// AVX-512F must be available. Each channel lane must contain an integer in
/// `0..=255`; `output` must point to 48 writable bytes. A masked source lane may
/// be zero and is expected to be repaired by the caller when necessary.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn store_rgb24_block(
    red: arch::__m512i,
    green: arch::__m512i,
    blue: arch::__m512i,
    output: *mut u8,
) {
    for chunk in 0..PACKING_CHUNKS.len() {
        let packing = &PACKING_CHUNKS[chunk];
        // SAFETY: each static index array contains sixteen initialized dwords;
        // the caller provides a 48-byte destination for the three stores.
        unsafe {
            let red_green_indices =
                arch::_mm512_loadu_si512(packing.red_green_indices.as_ptr().cast());
            let blue_indices = arch::_mm512_loadu_si512(packing.blue_indices.as_ptr().cast());
            let red_green = arch::_mm512_permutex2var_epi32(red, red_green_indices, green);
            let blue = arch::_mm512_permutexvar_epi32(blue_indices, blue);
            let channels = arch::_mm512_mask_mov_epi32(red_green, packing.blue_mask, blue);
            let bytes = arch::_mm512_cvtepi32_epi8(channels);
            arch::_mm_storeu_si128(output.add(chunk * 16).cast(), bytes);
        }
    }
}
