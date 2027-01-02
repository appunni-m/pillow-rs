//! AArch64 NEON FMA byte Blend blocks shared by exact native-byte strategies.

use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

/// Runs the archived block and tail policy after the injected context selected NEON.
// VERIFY: source=reviewed@2027-01-02/blend-neon-narrow; parity=pass@2027-01-02/native-arm64-blend; benchmark=pass@2027-01-02/blend-neon-workloads
#[allow(unsafe_code)]
pub(crate) fn execute(
    source: &DynamicImage,
    other: &DynamicImage,
    mode: Mode,
    channels: u8,
    alpha: f64,
) -> Result<DynamicImage, PilError> {
    super::execute_vector(
        source,
        other,
        mode,
        channels,
        alpha,
        |left, right, alpha| {
            // SAFETY: this entry is reachable only from a prepared NEON strategy;
            // its capability requirement checks AArch64 NEON before execution.
            unsafe { blend_block(left, right, alpha) }
        },
    )
}

#[allow(unsafe_code)]
#[inline]
#[target_feature(enable = "neon")]
// VERIFY: source=reviewed@2027-01-02/blend-neon-narrow; parity=pass@2027-01-02/native-arm64-blend; benchmark=pass@2027-01-02/blend-neon-workloads
unsafe fn blend_block(left: [u8; 16], right: [u8; 16], alpha: f32) -> [u8; 16] {
    use core::arch::aarch64::{
        float32x4_t, int16x4_t, uint16x4_t, vcombine_s16, vcombine_u8, vcvtq_f32_u32,
        vcvtq_s32_f32, vdupq_n_f32, vfmaq_f32, vget_high_u8, vget_high_u16, vget_low_u8,
        vget_low_u16, vld1q_u8, vmovl_u8, vmovl_u16, vqmovn_s32, vqmovun_s16, vst1q_u8, vsubq_f32,
    };

    #[inline(always)]
    // VERIFY: source=reviewed@2027-01-02/blend-neon-narrow; parity=pass@2027-01-02/native-arm64-blend; benchmark=pass@2027-01-02/blend-neon-workloads
    fn blend_four(left: uint16x4_t, right: uint16x4_t, alpha: float32x4_t) -> int16x4_t {
        // SAFETY: called only from the NEON target-feature boundary.
        #[allow(unsafe_code)]
        unsafe {
            let left = vcvtq_f32_u32(vmovl_u16(left));
            let right = vcvtq_f32_u32(vmovl_u16(right));
            let value = vfmaq_f32(left, vsubq_f32(right, left), alpha);
            // Saturating narrowing to unsigned bytes below supplies the clamp.
            vqmovn_s32(vcvtq_s32_f32(value))
        }
    }

    // SAFETY: the target-feature boundary establishes NEON. Each local array
    // contains sixteen initialized bytes; vector accesses remain in-bounds.
    unsafe {
        let left = vld1q_u8(left.as_ptr());
        let right = vld1q_u8(right.as_ptr());
        let alpha = vdupq_n_f32(alpha);
        let left_low = vmovl_u8(vget_low_u8(left));
        let left_high = vmovl_u8(vget_high_u8(left));
        let right_low = vmovl_u8(vget_low_u8(right));
        let right_high = vmovl_u8(vget_high_u8(right));
        let low = vcombine_s16(
            blend_four(vget_low_u16(left_low), vget_low_u16(right_low), alpha),
            blend_four(vget_high_u16(left_low), vget_high_u16(right_low), alpha),
        );
        let high = vcombine_s16(
            blend_four(vget_low_u16(left_high), vget_low_u16(right_high), alpha),
            blend_four(vget_high_u16(left_high), vget_high_u16(right_high), alpha),
        );
        let mut output = [0u8; 16];
        vst1q_u8(
            output.as_mut_ptr(),
            vcombine_u8(vqmovun_s16(low), vqmovun_s16(high)),
        );
        output
    }
}
