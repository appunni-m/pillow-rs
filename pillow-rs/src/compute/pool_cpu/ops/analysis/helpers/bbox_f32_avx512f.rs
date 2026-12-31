//! AVX-512F native-f32 row scans for exact-mode GetBBox strategies.

#![allow(unsafe_code)]

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

/// Scans RGB32F/RGBA32F pixels in four-pixel blocks, then the scalar tail.
///
/// # Safety
/// AVX-512F must be available. The row must contain three or four f32 samples
/// per pixel, be divisible by its sample count, and contain at least four
/// pixels.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) unsafe fn row_bounds<const CHANNELS: usize>(
    row: &[f32],
    alpha_only: bool,
) -> Option<(usize, usize)> {
    // SAFETY: the caller establishes AVX-512F availability and the row extent.
    unsafe { row_bounds_avx512f::<CHANNELS>(row, alpha_only) }
}

/// Target-feature leaf for three- and four-sample float pixels.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn row_bounds_avx512f<const CHANNELS: usize>(
    row: &[f32],
    alpha_only: bool,
) -> Option<(usize, usize)> {
    let pixels = row.len() / CHANNELS;
    let vector_pixels = pixels / 4 * 4;
    let sample_mask = ((1_u32 << (CHANNELS * 4)) - 1) as arch::__mmask16;
    let mut left = pixels;
    let mut right = 0usize;
    for start in (0..vector_pixels).step_by(4) {
        // SAFETY: the mask loads exactly four complete pixels (48 or 64 bytes).
        let samples = unsafe {
            arch::_mm512_maskz_loadu_epi32(sample_mask, row.as_ptr().add(start * CHANNELS).cast())
        };
        // SAFETY: the comparison uses only initialized lanes from the masked load.
        let nonzero_samples =
            { arch::_mm512_cmpneq_epi32_mask(samples, arch::_mm512_setzero_si512()) };
        let active_pixels = if CHANNELS == 3 {
            (nonzero_samples | (nonzero_samples >> 1) | (nonzero_samples >> 2)) & 0x1249
        } else if alpha_only {
            (nonzero_samples & 0x8888) >> 3
        } else {
            (nonzero_samples
                | (nonzero_samples >> 1)
                | (nonzero_samples >> 2)
                | (nonzero_samples >> 3))
                & 0x1111
        };
        if active_pixels != 0 {
            let first = active_pixels.trailing_zeros() as usize / CHANNELS;
            let last = (15 - active_pixels.leading_zeros() as usize) / CHANNELS;
            left = left.min(start + first);
            right = right.max(start + last);
        }
    }
    for pixel in vector_pixels..pixels {
        let offset = pixel * CHANNELS;
        let active = if CHANNELS == 4 && alpha_only {
            row[offset + 3].to_bits() != 0
        } else {
            row[offset..offset + CHANNELS]
                .iter()
                .any(|sample| sample.to_bits() != 0)
        };
        if active {
            left = left.min(pixel);
            right = pixel;
        }
    }
    (left <= right).then_some((left, right))
}
