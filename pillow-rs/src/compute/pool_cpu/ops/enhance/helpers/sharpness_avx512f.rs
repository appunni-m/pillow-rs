//! AVX-512F L-mode Sharpness kernel using contiguous byte windows.

#![allow(unsafe_code)] // The exact-mode strategy validates AVX-512F and the complete image extent.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::error::PilError;
use crate::raster::{GrayImage, ImageBuffer};

pub(crate) mod f32_carrier;
pub(crate) mod f32_samples;
pub(crate) mod i32_carrier;
pub(crate) mod u16_samples;

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const LANES: usize = 16;
const MIN_VECTOR_WIDTH: usize = LANES + 2;
const CENTER_INDICES: [i32; LANES] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 30];
const RIGHT_INDICES: [i32; LANES] = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 30, 31];

/// Apply the exact rounded 3x3 filter and float32 Sharpness blend to L bytes.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 1)?;
    let (width, height) = (source.width() as usize, source.height() as usize);
    if !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
        || width < MIN_VECTOR_WIDTH
        || height < 3
        || !factor.is_finite()
        || source.as_raw().len() != dimensions.total_bytes()
    {
        return Err(PilError::InternalError(
            "Sharpness AVX-512F received an ineligible L layout".into(),
        ));
    }
    let input = source.as_raw();
    let alpha = factor as f32;
    let mut output = try_copy_bytes(input)?;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for y in 0..height {
        if y == 0 || y + 1 == height {
            for x in 0..width {
                output[y * width + x] = scalar_sample(input, width, height, x, y, alpha);
                scalar_tail += 1;
            }
            continue;
        }
        output[y * width] = scalar_sample(input, width, height, 0, y, alpha);
        scalar_tail += 1;
        let mut x = 1usize;
        while x + LANES < width {
            // SAFETY: runtime dispatch checked AVX-512F and the loop condition
            // keeps every 16-byte horizontal window inside the source row.
            unsafe { filter_block(input, &mut output, width, y, x, alpha) };
            vector_blocks += 1;
            x += LANES;
        }
        while x < width {
            output[y * width + x] = scalar_sample(input, width, height, x, y, alpha);
            scalar_tail += 1;
            x += 1;
        }
    }
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    crate::compute::record_pipeline_operation_path("avx512f");
    ImageBuffer::from_raw(source.width(), source.height(), output).ok_or_else(|| {
        PilError::InternalError("Sharpness AVX-512F output dimensions were invalid".into())
    })
}

// Scalar edges and tails retain the shared FMA blend, including f64 factors
// that are finite before narrowing but overflow to float32 infinity.
// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn scalar_sample(input: &[u8], width: usize, height: usize, x: usize, y: usize, alpha: f32) -> u8 {
    let sample = input[y * width + x];
    let smooth = if x > 0 && x + 1 < width && y > 0 && y + 1 < height {
        let above = (y - 1) * width + x;
        let below = (y + 1) * width + x;
        let weighted = u16::from(input[below - 1])
            + u16::from(input[below])
            + u16::from(input[below + 1])
            + u16::from(input[y * width + x - 1])
            + u16::from(sample) * 5
            + u16::from(input[y * width + x + 1])
            + u16::from(input[above - 1])
            + u16::from(input[above])
            + u16::from(input[above + 1]);
        ((weighted + 6) / 13) as u8
    } else {
        sample
    };
    super::sharpness_vector::blend_value(sample, smooth, alpha)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn filter_block(
    input: &[u8],
    output: &mut [u8],
    width: usize,
    y: usize,
    x: usize,
    alpha: f32,
) {
    let above = (y - 1) * width;
    let center = y * width;
    let below = (y + 1) * width;
    // SAFETY: each row is interior and the block bound covers both input windows.
    let (center_indices, right_indices) = unsafe {
        (
            arch::_mm512_loadu_si512(CENTER_INDICES.as_ptr().cast()),
            arch::_mm512_loadu_si512(RIGHT_INDICES.as_ptr().cast()),
        )
    };
    // SAFETY: the current row and its 3x3 neighbors are within the image.
    let (above_left, above_middle, above_right) =
        unsafe { load_row_taps(input, above, x, center_indices, right_indices) };
    // SAFETY: the current row and its 3x3 neighbors are within the image.
    let (center_left, center_middle, center_right) =
        unsafe { load_row_taps(input, center, x, center_indices, right_indices) };
    // SAFETY: the current row and its 3x3 neighbors are within the image.
    let (below_left, below_middle, below_right) =
        unsafe { load_row_taps(input, below, x, center_indices, right_indices) };
    // Preserve the unweighted center for the final Sharpness blend.
    let original = center_middle;
    // SAFETY: filter_block is reached only after AVX-512F runtime selection.
    // For every numerator through 3,321, this reciprocal gives floor(n / 13)
    // exactly and replaces scalar division by thirteen.
    let smooth = {
        let center_weighted = arch::_mm512_mullo_epi32(center_middle, arch::_mm512_set1_epi32(5));
        let weighted = arch::_mm512_add_epi32(above_left, above_middle);
        let weighted = arch::_mm512_add_epi32(weighted, above_right);
        let weighted = arch::_mm512_add_epi32(weighted, center_left);
        let weighted = arch::_mm512_add_epi32(weighted, center_weighted);
        let weighted = arch::_mm512_add_epi32(weighted, center_right);
        let weighted = arch::_mm512_add_epi32(weighted, below_left);
        let weighted = arch::_mm512_add_epi32(weighted, below_middle);
        let weighted = arch::_mm512_add_epi32(weighted, below_right);
        arch::_mm512_srli_epi32::<18>(arch::_mm512_mullo_epi32(
            arch::_mm512_add_epi32(weighted, arch::_mm512_set1_epi32(6)),
            arch::_mm512_set1_epi32(20_165),
        ))
    };
    // SAFETY: the loop bound guarantees sixteen output bytes in this row.
    unsafe {
        blend_and_store(output, center + x, original, smooth, alpha);
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_row_taps(
    input: &[u8],
    row: usize,
    x: usize,
    center_indices: arch::__m512i,
    right_indices: arch::__m512i,
) -> (arch::__m512i, arch::__m512i, arch::__m512i) {
    // SAFETY: filter_block bounds both loads through the final required byte,
    // x + 16. The overlapping window keeps every loaded byte inside the row.
    unsafe {
        let first = load_bytes(input, row + x - 1);
        let second = load_bytes(input, row + x + 1);
        (
            first,
            arch::_mm512_permutex2var_epi32(first, center_indices, second),
            arch::_mm512_permutex2var_epi32(first, right_indices, second),
        )
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_bytes(input: &[u8], offset: usize) -> arch::__m512i {
    // SAFETY: filter_block validates the full 16-byte slice before each load.
    unsafe {
        let bytes = arch::_mm_loadu_si128(input.as_ptr().add(offset).cast());
        arch::_mm512_cvtepu8_epi32(bytes)
    }
}

// VERIFY: source=reviewed@2027-01-01/blend-boundaries; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn blend_and_store(
    output: &mut [u8],
    offset: usize,
    original: arch::__m512i,
    smooth: arch::__m512i,
    alpha: f32,
) {
    // SAFETY: filter_block validated the output range and all source tap windows.
    unsafe {
        let original = arch::_mm512_cvtepi32_ps(original);
        let smooth = arch::_mm512_cvtepi32_ps(smooth);
        let value = arch::_mm512_add_ps(
            smooth,
            arch::_mm512_mul_ps(
                arch::_mm512_set1_ps(alpha),
                arch::_mm512_sub_ps(original, smooth),
            ),
        );
        let value = arch::_mm512_min_ps(
            arch::_mm512_set1_ps(255.0),
            arch::_mm512_max_ps(arch::_mm512_setzero_ps(), value),
        );
        // Unordered FMA lanes convert to the indefinite i32; byte truncation
        // yields zero, matching Rust's scalar NaN-to-u8 cast.
        let bytes = arch::_mm512_cvtepi32_epi8(arch::_mm512_cvttps_epi32(value));
        arch::_mm_storeu_si128(output.as_mut_ptr().add(offset).cast(), bytes);
    }
}
