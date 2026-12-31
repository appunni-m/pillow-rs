//! I-mode Filter5x5 arithmetic policies shared by architecture strategies.

// Bound the uniformity scan so it cannot add an unbounded pass over large inputs.
const I32_UNIFORM_FILTER5X5_MAX_PIXELS: usize = 1024 * 1024;

pub(in crate::compute::pool_cpu::ops::filter::i32) trait F32MulAdd {
    fn mul_add(&self, sample: f32, weight: f32, accumulator: f32) -> f32;

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    #[inline(always)]
    fn kernel_row_5(&self, pixels: [f32; 5], kernel: &[f32]) -> f32 {
        let sum = pixels[1] * kernel[1];
        let sum = self.mul_add(pixels[0], kernel[0], sum);
        let sum = self.mul_add(pixels[2], kernel[2], sum);
        let sum = self.mul_add(pixels[3], kernel[3], sum);
        self.mul_add(pixels[4], kernel[4], sum)
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn supports_binomial_factorization(&self) -> bool {
        true
    }
}

/// x86 Pillow arithmetic, which rounds each product before adding it.
pub(in crate::compute::pool_cpu::ops::filter::i32) struct X86SeparateMulAdd;

impl F32MulAdd for X86SeparateMulAdd {
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    #[inline(always)]
    fn mul_add(&self, sample: f32, weight: f32, accumulator: f32) -> f32 {
        accumulator + sample * weight
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    #[inline(always)]
    fn kernel_row_5(&self, pixels: [f32; 5], kernel: &[f32]) -> f32 {
        let sum = pixels[0] * kernel[0];
        let sum = sum + pixels[1] * kernel[1];
        let sum = sum + pixels[2] * kernel[2];
        let sum = sum + pixels[3] * kernel[3];
        sum + pixels[4] * kernel[4]
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn supports_binomial_factorization(&self) -> bool {
        false
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter::i32) fn uniform_i32_filter5x5_is_identity_with_arithmetic<
    F: F32MulAdd,
>(
    raw: &[u8],
    width: usize,
    height: usize,
    kernel: &[f32; 25],
    rounding_bias: f32,
    arithmetic: &F,
) -> bool {
    if width < 5 || height < 5 {
        return false;
    }
    let Some(pixel_count) = width.checked_mul(height) else {
        return false;
    };
    if pixel_count == 0 || pixel_count > I32_UNIFORM_FILTER5X5_MAX_PIXELS {
        return false;
    }
    let Some(expected_len) = pixel_count.checked_mul(4) else {
        return false;
    };
    if raw.len() != expected_len {
        return false;
    }
    let first = &raw[..4];
    if !raw.chunks_exact(4).skip(1).all(|pixel| pixel == first) {
        return false;
    }

    let sample_i32 = i32::from_le_bytes([first[0], first[1], first[2], first[3]]);
    let sample = sample_i32 as f32;
    let row0 = arithmetic.kernel_row_5([sample; 5], &kernel[0..5]);
    let row1 = arithmetic.kernel_row_5([sample; 5], &kernel[5..10]);
    let row2 = arithmetic.kernel_row_5([sample; 5], &kernel[10..15]);
    let row3 = arithmetic.kernel_row_5([sample; 5], &kernel[15..20]);
    let row4 = arithmetic.kernel_row_5([sample; 5], &kernel[20..25]);
    let mut value = rounding_bias;
    value += row0;
    value += row1;
    value += row2;
    value += row3;
    value += row4;
    let filtered = if value >= 0.0 { value as i32 } else { 0 };
    filtered == sample_i32
}
