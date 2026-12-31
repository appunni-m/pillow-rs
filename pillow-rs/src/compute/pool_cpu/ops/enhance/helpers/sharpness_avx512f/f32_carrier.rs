//! AVX-512F Sharpness for the native one-f32-sample carrier.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::error::PilError;
use crate::raster::{ImageBuffer, RgbaImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const LANES: usize = 16;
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
            "Sharpness AVX-512F received an ineligible F32 layout".into(),
        ));
    }
    let mut output = try_copy_bytes(input)?;
    let alpha = factor as f32;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for y in 1..height - 1 {
        let mut x = 1usize;
        while x + LANES < width {
            // SAFETY: the guard and loop bound keep all row taps in the image.
            unsafe { filter_block(input, &mut output, width, y, x, alpha) };
            vector_blocks += 1;
            x += LANES;
        }
        while x + 1 < width {
            sharpen_sample(input, &mut output, width, y, x, alpha);
            scalar_tail += 1;
            x += 1;
        }
    }
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    crate::compute::record_pipeline_operation_path("avx512f");
    ImageBuffer::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("invalid AVX-512F F32 output layout".into()))
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn sharpen_sample(input: &[u8], output: &mut [u8], width: usize, y: usize, x: usize, alpha: f32) {
    let index = y * width + x;
    let original = super::super::sharpness::read_f32(input, index);
    let above = index - width;
    let below = index + width;
    let smooth = (super::super::sharpness::read_f32(input, below - 1)
        + super::super::sharpness::read_f32(input, below)
        + super::super::sharpness::read_f32(input, below + 1)
        + super::super::sharpness::read_f32(input, index - 1)
        + original * 5.0
        + super::super::sharpness::read_f32(input, index + 1)
        + super::super::sharpness::read_f32(input, above - 1)
        + super::super::sharpness::read_f32(input, above)
        + super::super::sharpness::read_f32(input, above + 1))
        / 13.0;
    super::super::sharpness::write_f32(output, index, alpha.mul_add(original - smooth, smooth));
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
    // SAFETY: the caller validated each 16-sample window through x + 16.
    let (above_left, above_mid, above_right) = unsafe {
        (
            load_f32(input, above + x - 1),
            load_f32(input, above + x),
            load_f32(input, above + x + 1),
        )
    };
    // SAFETY: the caller validated each 16-sample window through x + 16.
    let (center_left, original, center_right) = unsafe {
        (
            load_f32(input, center + x - 1),
            load_f32(input, center + x),
            load_f32(input, center + x + 1),
        )
    };
    // SAFETY: the caller validated each 16-sample window through x + 16.
    let (below_left, below_mid, below_right) = unsafe {
        (
            load_f32(input, below + x - 1),
            load_f32(input, below + x),
            load_f32(input, below + x + 1),
        )
    };
    // Keep the Default sum order and f32 division for every pixel lane.
    let center_weighted = { arch::_mm512_mul_ps(original, arch::_mm512_set1_ps(5.0)) };
    let weighted = { arch::_mm512_add_ps(below_left, below_mid) };
    let weighted = { arch::_mm512_add_ps(weighted, below_right) };
    let weighted = { arch::_mm512_add_ps(weighted, center_left) };
    let weighted = { arch::_mm512_add_ps(weighted, center_weighted) };
    let weighted = { arch::_mm512_add_ps(weighted, center_right) };
    let weighted = { arch::_mm512_add_ps(weighted, above_left) };
    let weighted = { arch::_mm512_add_ps(weighted, above_mid) };
    let weighted = { arch::_mm512_add_ps(weighted, above_right) };
    let smooth = { arch::_mm512_div_ps(weighted, arch::_mm512_set1_ps(13.0)) };
    let delta = { arch::_mm512_sub_ps(original, smooth) };
    let value = { arch::_mm512_fmadd_ps(arch::_mm512_set1_ps(alpha), delta, smooth) };
    // SAFETY: the output vector covers exactly sixteen interior pixels.
    unsafe { store_f32(output, center + x, value) };
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_f32(input: &[u8], sample: usize) -> arch::__m512 {
    // SAFETY: filter_block validates the complete 64-byte source window.
    unsafe { arch::_mm512_loadu_ps(input.as_ptr().add(sample * 4).cast()) }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn store_f32(output: &mut [u8], sample: usize, value: arch::__m512) {
    // SAFETY: filter_block validates the complete 64-byte destination range.
    unsafe { arch::_mm512_storeu_ps(output.as_mut_ptr().add(sample * 4).cast(), value) };
}
