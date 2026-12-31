//! Native SIMD conversion from byte luma samples to I32 and F32 carriers.

use wide::{u16x8, u32x8};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn to_i32_bytes(samples: [u8; 8]) -> [u8; 32] {
    let values = widen(samples).to_array();
    sample_words_to_bytes(values)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn to_f32_bytes(samples: [u8; 8]) -> [u8; 32] {
    let values = widen(samples);
    let mut bits = u32x8::splat(0);
    for exponent in 0..8u32 {
        let base = 1u32 << exponent;
        let range = values.simd_ge(u32x8::splat(base)) & values.simd_lt(u32x8::splat(base << 1));
        let mantissa = (values - u32x8::splat(base)) << (23 - exponent);
        let encoded = u32x8::splat((exponent + 127) << 23) | mantissa;
        bits = range.select(encoded, bits);
    }
    sample_words_to_bytes(bits.to_array())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
fn widen(samples: [u8; 8]) -> u32x8 {
    u32x8::from(u16x8::new(samples.map(u16::from)))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
fn sample_words_to_bytes(values: [u32; 8]) -> [u8; 32] {
    let mut output = [0u8; 32];
    for (bytes, value) in output.chunks_exact_mut(4).zip(values) {
        bytes.copy_from_slice(&value.to_le_bytes());
    }
    output
}
