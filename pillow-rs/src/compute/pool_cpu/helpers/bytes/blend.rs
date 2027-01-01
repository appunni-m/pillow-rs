//! Native Pillow byte-blend arithmetic shared by CPU operations.

/// Match the contraction behavior of the pinned native Pillow build.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
#[inline]
pub(crate) fn blend_float(base: f32, delta: f32, alpha: f32) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        alpha.mul_add(delta, base)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        base + alpha * delta
    }
}
