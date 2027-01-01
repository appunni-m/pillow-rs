//! Numeric rounding shared by CPU and GPU resampling.

/// Pillow's `ROUND_UP`: `(int)((value) >= 0 ? value + 0.5 : value - 0.5)`.
// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn round_up(value: f64) -> f64 {
    if value >= 0.0 {
        (value + 0.5).trunc()
    } else {
        (value - 0.5).trunc()
    }
}
/// Evaluates a resampling tap using the reference platform's contraction.
// VERIFY: source=reviewed@2027-01-01/resample-tap-order; parity=pending; benchmark=pending
#[inline(always)]
pub(crate) fn sample_multiply_add(weight: f64, sample: f64, sum: f64) -> f64 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        weight * sample + sum
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        weight.mul_add(sample, sum)
    }
}
