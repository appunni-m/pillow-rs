//! Native Pillow byte-blend arithmetic shared by CPU operations.

/// Evaluate a blend using the contraction policy selected by its owner.
// VERIFY: source=reviewed@2027-01-02/sharpness-vector-architecture; parity=pending; benchmark=pending
#[inline(always)]
pub(crate) fn blend_float_with<const FUSED: bool>(base: f32, delta: f32, alpha: f32) -> f32 {
    if FUSED {
        alpha.mul_add(delta, base)
    } else {
        base + alpha * delta
    }
}

/// Compatibility sequence for operations still using the native baseline.
// VERIFY: source=reviewed@2027-01-02/sharpness-vector-architecture; parity=pending; benchmark=pending
#[inline(always)]
pub(crate) fn blend_float(base: f32, delta: f32, alpha: f32) -> f32 {
    blend_float_with::<{ cfg!(target_arch = "aarch64") }>(base, delta, alpha)
}
