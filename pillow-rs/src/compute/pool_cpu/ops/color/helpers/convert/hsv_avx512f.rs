//! AVX-512F HSV arithmetic shared by packed RGB-family source strategies.

#![allow(unsafe_code, reason = "intrinsics are called only by AVX-512F leaves")]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const PIXELS_PER_BLOCK: usize = 16;

pub(crate) struct HsvBlock {
    red: [i32; PIXELS_PER_BLOCK],
    green: [i32; PIXELS_PER_BLOCK],
    maximum: [i32; PIXELS_PER_BLOCK],
    delta: [i32; PIXELS_PER_BLOCK],
    red_ratio: [f32; PIXELS_PER_BLOCK],
    green_ratio: [f32; PIXELS_PER_BLOCK],
    blue_ratio: [f32; PIXELS_PER_BLOCK],
    saturation: [f32; PIXELS_PER_BLOCK],
}

/// Computes HSV channel state from the source strategy's gathered RGB lanes.
///
/// # Safety
/// AVX-512F must be available. The first fifteen lanes must contain RGB byte
/// values; callers handle lane 15 scalarly.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn calculate_hsv_lanes(
    red: arch::__m512i,
    green: arch::__m512i,
    blue: arch::__m512i,
) -> HsvBlock {
    let zero = arch::_mm512_setzero_si512();
    let one = arch::_mm512_set1_ps(1.0);
    let maximum = arch::_mm512_max_epi32(red, arch::_mm512_max_epi32(green, blue));
    let minimum = arch::_mm512_min_epi32(red, arch::_mm512_min_epi32(green, blue));
    let delta = arch::_mm512_sub_epi32(maximum, minimum);
    let max_float = arch::_mm512_cvtepi32_ps(maximum);
    let delta_float = arch::_mm512_cvtepi32_ps(delta);
    let nonzero_delta = arch::_mm512_cmpneq_epi32_mask(delta, zero);
    let nonzero_max = arch::_mm512_cmpneq_epi32_mask(maximum, zero);
    let safe_delta = arch::_mm512_mask_blend_ps(nonzero_delta, one, delta_float);
    let safe_max = arch::_mm512_mask_blend_ps(nonzero_max, one, max_float);
    let red_ratio = arch::_mm512_div_ps(
        arch::_mm512_cvtepi32_ps(arch::_mm512_sub_epi32(maximum, red)),
        safe_delta,
    );
    let green_ratio = arch::_mm512_div_ps(
        arch::_mm512_cvtepi32_ps(arch::_mm512_sub_epi32(maximum, green)),
        safe_delta,
    );
    let blue_ratio = arch::_mm512_div_ps(
        arch::_mm512_cvtepi32_ps(arch::_mm512_sub_epi32(maximum, blue)),
        safe_delta,
    );
    let saturation = arch::_mm512_div_ps(delta_float, safe_max);
    let mut red_lanes = [0; PIXELS_PER_BLOCK];
    let mut green_lanes = [0; PIXELS_PER_BLOCK];
    let mut maximum_lanes = [0; PIXELS_PER_BLOCK];
    let mut delta_lanes = [0; PIXELS_PER_BLOCK];
    let mut red_ratio_lanes = [0.0; PIXELS_PER_BLOCK];
    let mut green_ratio_lanes = [0.0; PIXELS_PER_BLOCK];
    let mut blue_ratio_lanes = [0.0; PIXELS_PER_BLOCK];
    let mut saturation_lanes = [0.0; PIXELS_PER_BLOCK];
    // SAFETY: each local array holds all sixteen dword or f32 vector lanes.
    unsafe {
        arch::_mm512_storeu_si512(red_lanes.as_mut_ptr().cast(), red);
        arch::_mm512_storeu_si512(green_lanes.as_mut_ptr().cast(), green);
        arch::_mm512_storeu_si512(maximum_lanes.as_mut_ptr().cast(), maximum);
        arch::_mm512_storeu_si512(delta_lanes.as_mut_ptr().cast(), delta);
        arch::_mm512_storeu_ps(red_ratio_lanes.as_mut_ptr(), red_ratio);
        arch::_mm512_storeu_ps(green_ratio_lanes.as_mut_ptr(), green_ratio);
        arch::_mm512_storeu_ps(blue_ratio_lanes.as_mut_ptr(), blue_ratio);
        arch::_mm512_storeu_ps(saturation_lanes.as_mut_ptr(), saturation);
    }
    HsvBlock {
        red: red_lanes,
        green: green_lanes,
        maximum: maximum_lanes,
        delta: delta_lanes,
        red_ratio: red_ratio_lanes,
        green_ratio: green_ratio_lanes,
        blue_ratio: blue_ratio_lanes,
        saturation: saturation_lanes,
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn vector_pixel(block: &HsvBlock, lane: usize) -> [u8; 3] {
    let red = block.red[lane];
    let green = block.green[lane];
    let maximum = block.maximum[lane];
    if block.delta[lane] == 0 {
        return [0, 0, maximum as u8];
    }
    let hue = if red == maximum {
        (f64::from(block.blue_ratio[lane]) - f64::from(block.green_ratio[lane])) as f32
    } else if green == maximum {
        (2.0_f64 + f64::from(block.red_ratio[lane]) - f64::from(block.blue_ratio[lane])) as f32
    } else {
        (4.0_f64 + f64::from(block.green_ratio[lane]) - f64::from(block.red_ratio[lane])) as f32
    };
    let hue_stored = (((f64::from(hue) / 6.0) + 1.0) % 1.0) as f32;
    let hue_byte = (f64::from(hue_stored) * 255.0) as u8;
    let saturation_byte = (f64::from(block.saturation[lane]) * 255.0) as u8;
    [hue_byte, saturation_byte, maximum as u8]
}
