//! AVX-512F Sharpness for the native signed 32-bit carrier.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::error::PilError;
use crate::raster::{ImageBuffer, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const LANES: usize = 8;
const MIN_VECTOR_WIDTH: usize = LANES + 2;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbaImage,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let (width, height) = (source.width() as usize, source.height() as usize);
    let input = source
        .as_raw()
        .get(..dimensions.total_bytes())
        .ok_or_else(|| {
            PilError::InternalError("Sharpness AVX-512F source storage is too short".into())
        })?;
    if !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
        || width < MIN_VECTOR_WIDTH
        || height < 3
        || !factor.is_finite()
    {
        return Err(PilError::InternalError(
            "Sharpness AVX-512F received an ineligible I32 layout".into(),
        ));
    }
    let mut output = try_copy_bytes(input)?;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for y in 1..height - 1 {
        let mut x = 1usize;
        while x + LANES < width {
            // SAFETY: the guard and loop bound keep all row taps in the image.
            unsafe { filter_block(input, &mut output, width, y, x, factor) };
            vector_blocks += 1;
            x += LANES;
        }
        while x + 1 < width {
            sharpen_sample(input, &mut output, width, y, x, factor);
            scalar_tail += 1;
            x += 1;
        }
    }
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    crate::compute::record_pipeline_operation_path("avx512f");
    ImageBuffer::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("invalid AVX-512F I32 output layout".into()))
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn sharpen_sample(input: &[u8], output: &mut [u8], width: usize, y: usize, x: usize, factor: f64) {
    let index = y * width + x;
    let original = super::super::sharpness::read_i32(input, index);
    let above = index - width;
    let below = index + width;
    let weighted = i64::from(super::super::sharpness::read_i32(input, below - 1))
        + i64::from(super::super::sharpness::read_i32(input, below))
        + i64::from(super::super::sharpness::read_i32(input, below + 1))
        + i64::from(super::super::sharpness::read_i32(input, index - 1))
        + i64::from(original) * 5
        + i64::from(super::super::sharpness::read_i32(input, index + 1))
        + i64::from(super::super::sharpness::read_i32(input, above - 1))
        + i64::from(super::super::sharpness::read_i32(input, above))
        + i64::from(super::super::sharpness::read_i32(input, above + 1));
    let smooth = weighted as f64 / 13.0;
    let value = factor.mul_add(f64::from(original) - smooth, smooth) as i32;
    super::super::sharpness::write_i32(output, index, value);
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn filter_block(
    input: &[u8],
    output: &mut [u8],
    width: usize,
    y: usize,
    x: usize,
    factor: f64,
) {
    let above = (y - 1) * width;
    let center_row = y * width;
    let below = (y + 1) * width;
    // SAFETY: the caller validates eight dword samples at every tap position.
    let (al, am, ar) = unsafe {
        (
            load_i64(input, above + x - 1),
            load_i64(input, above + x),
            load_i64(input, above + x + 1),
        )
    };
    // SAFETY: the caller validates eight dword samples at every tap position.
    let (cl, original_raw, cr) = unsafe {
        (
            load_i64(input, center_row + x - 1),
            load_i32(input, center_row + x),
            load_i64(input, center_row + x + 1),
        )
    };
    // SAFETY: the caller validates eight dword samples at every tap position.
    let (bl, bm, br) = unsafe {
        (
            load_i64(input, below + x - 1),
            load_i64(input, below + x),
            load_i64(input, below + x + 1),
        )
    };
    let center_wide = { arch::_mm512_cvtepi32_epi64(original_raw) };
    let center_five =
        { arch::_mm512_add_epi64(center_wide, arch::_mm512_slli_epi64::<2>(center_wide)) };
    let weighted = { arch::_mm512_add_epi64(bl, bm) };
    let weighted = { arch::_mm512_add_epi64(weighted, br) };
    let weighted = { arch::_mm512_add_epi64(weighted, cl) };
    let weighted = { arch::_mm512_add_epi64(weighted, center_five) };
    let weighted = { arch::_mm512_add_epi64(weighted, cr) };
    let weighted = { arch::_mm512_add_epi64(weighted, al) };
    let weighted = { arch::_mm512_add_epi64(weighted, am) };
    let weighted = { arch::_mm512_add_epi64(weighted, ar) };
    let smooth = unsafe { weighted_to_f64(weighted) };
    let smooth = { arch::_mm512_div_pd(smooth, arch::_mm512_set1_pd(13.0)) };
    let original = { arch::_mm512_cvtepi32_pd(original_raw) };
    let delta = { arch::_mm512_sub_pd(original, smooth) };
    let value = { arch::_mm512_fmadd_pd(arch::_mm512_set1_pd(factor), delta, smooth) };
    let result = unsafe { saturating_i32(value) };
    // SAFETY: the block covers exactly eight interior dword samples.
    unsafe {
        arch::_mm256_storeu_si256(output.as_mut_ptr().add((center_row + x) * 4).cast(), result)
    };
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_i32(input: &[u8], sample: usize) -> arch::__m256i {
    // SAFETY: filter_block validates the complete 32-byte sample range.
    unsafe { arch::_mm256_loadu_si256(input.as_ptr().add(sample * 4).cast()) }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_i64(input: &[u8], sample: usize) -> arch::__m512i {
    // SAFETY: filter_block validates the complete 32-byte sample range.
    let samples = unsafe { load_i32(input, sample) };
    arch::_mm512_cvtepi32_epi64(samples)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn weighted_to_f64(weighted: arch::__m512i) -> arch::__m512d {
    // Every weighted sum is below 2^35. Splitting at bit 32 reconstructs it
    // exactly in f64 without AVX-512DQ's signed-i64 conversion instruction.
    let high_words = { arch::_mm512_srai_epi64::<32>(weighted) };
    let high = { arch::_mm512_cvtepi64_epi32(high_words) };
    let low_raw = { arch::_mm512_cvtepi64_epi32(weighted) };
    let high = { arch::_mm512_cvtepi32_pd(high) };
    let low_signs = { arch::_mm256_movemask_ps(arch::_mm256_castsi256_ps(low_raw)) as u8 };
    let low = { arch::_mm512_cvtepi32_pd(low_raw) };
    let low_unsigned =
        { arch::_mm512_mask_add_pd(low, low_signs, low, arch::_mm512_set1_pd(4_294_967_296.0)) };
    let high_scaled = { arch::_mm512_mul_pd(high, arch::_mm512_set1_pd(4_294_967_296.0)) };
    arch::_mm512_add_pd(high_scaled, low_unsigned)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn saturating_i32(value: arch::__m512d) -> arch::__m256i {
    let unordered = { arch::_mm512_cmp_pd_mask(value, value, arch::_CMP_UNORD_Q) };
    let value = { arch::_mm512_mask_mov_pd(value, unordered, arch::_mm512_setzero_pd()) };
    let value = { arch::_mm512_max_pd(value, arch::_mm512_set1_pd(f64::from(i32::MIN))) };
    let value = { arch::_mm512_min_pd(value, arch::_mm512_set1_pd(f64::from(i32::MAX))) };
    arch::_mm512_cvttpd_epi32(value)
}
