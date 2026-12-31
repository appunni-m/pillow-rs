//! AVX-512F Sharpness for native interleaved float32 samples.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::sample::copy::try_copy_samples;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const LANES: usize = 16;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute_image<P, const CHANNELS: usize, const ACTIVE: usize>(
    source: &ImageBuffer<P, Vec<f32>>,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<P, Vec<f32>>, PilError>
where
    P: Pixel<Subpixel = f32>,
{
    if usize::from(P::CHANNEL_COUNT) != CHANNELS {
        return Err(PilError::InternalError(
            "Sharpness AVX-512F f32 mode did not match its pixel layout".into(),
        ));
    }
    let samples = execute::<CHANNELS, ACTIVE>(
        source.as_raw(),
        source.width(),
        source.height(),
        factor,
        selection,
    )?;
    ImageBuffer::from_raw(source.width(), source.height(), samples)
        .ok_or_else(|| PilError::InternalError("invalid AVX-512F f32 output layout".into()))
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
pub(crate) fn execute<const CHANNELS: usize, const ACTIVE: usize>(
    source: &[f32],
    width: u32,
    height: u32,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Vec<f32>, PilError> {
    let dimensions = checked_dimensions::<CHANNELS, ACTIVE>(width, height)?;
    let minimum_width = (LANES + CHANNELS - 1) / CHANNELS + 2;
    if !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
        || (width as usize) < minimum_width
        || height < 3
        || !factor.is_finite()
    {
        return Err(PilError::InternalError(
            "Sharpness AVX-512F received an ineligible f32 request".into(),
        ));
    }
    let source = source
        .get(..dimensions.total_bytes() / std::mem::size_of::<f32>())
        .ok_or_else(|| {
            PilError::InternalError("Sharpness AVX-512F source storage is too short".into())
        })?;
    let (width, height, alpha) = (width as usize, height as usize, factor as f32);
    let mut output = try_copy_samples(source)?;
    let (vector_blocks, scalar_tail) =
        filter_rows::<CHANNELS, ACTIVE>(source, &mut output, width, height, alpha);
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    crate::compute::record_pipeline_operation_path("avx512f");
    if output.len() != dimensions.total_bytes() / std::mem::size_of::<f32>() {
        return Err(PilError::InternalError(
            "invalid AVX-512F f32 output extent".into(),
        ));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn checked_dimensions<const CHANNELS: usize, const ACTIVE: usize>(
    width: u32,
    height: u32,
) -> Result<CheckedDims, PilError> {
    if CHANNELS == 0 || ACTIVE == 0 || ACTIVE > CHANNELS {
        return Err(PilError::InternalError(
            "Sharpness declared an invalid AVX-512F f32 channel layout".into(),
        ));
    }
    let bytes_per_pixel = CHANNELS
        .checked_mul(std::mem::size_of::<f32>())
        .and_then(|bytes| u8::try_from(bytes).ok())
        .ok_or_else(|| PilError::DimensionError("Sharpness f32 pixel width overflow".into()))?;
    let dimensions = CheckedDims::new_allow_empty(width, height, bytes_per_pixel)?;
    (width as usize)
        .checked_mul(CHANNELS)
        .ok_or_else(|| PilError::DimensionError("Sharpness f32 row width overflow".into()))?;
    let expected_samples = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(CHANNELS))
        .ok_or_else(|| PilError::DimensionError("Sharpness sample extent overflow".into()))?;
    let expected_bytes = expected_samples
        .checked_mul(std::mem::size_of::<f32>())
        .ok_or_else(|| PilError::DimensionError("Sharpness byte extent overflow".into()))?;
    if expected_bytes != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "Sharpness f32 dimensions did not match their sample layout".into(),
        ));
    }
    Ok(dimensions)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn filter_rows<const CHANNELS: usize, const ACTIVE: usize>(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    alpha: f32,
) -> (u64, u64) {
    let row_stride = width * CHANNELS;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;
    for y in 1..height.saturating_sub(1) {
        let row_start = y * row_stride;
        let interior_end = row_start + row_stride - CHANNELS;
        let mut sample = row_start + CHANNELS;
        while sample + LANES <= interior_end {
            // SAFETY: checked dimensions and the interior range bound all nine tap windows.
            unsafe { filter_block::<CHANNELS, ACTIVE>(input, output, row_stride, sample, alpha) };
            vector_blocks += 1;
            sample += LANES;
        }
        while sample < interior_end {
            sharpen_sample::<CHANNELS, ACTIVE>(input, output, row_stride, sample, alpha);
            scalar_tail += 1;
            sample += 1;
        }
    }
    (vector_blocks, scalar_tail)
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn sharpen_sample<const CHANNELS: usize, const ACTIVE: usize>(
    input: &[f32],
    output: &mut [f32],
    row_stride: usize,
    sample: usize,
    alpha: f32,
) {
    if sample % CHANNELS >= ACTIVE {
        return;
    }
    let original = input[sample];
    let smooth = (input[sample + row_stride - CHANNELS]
        + input[sample + row_stride]
        + input[sample + row_stride + CHANNELS]
        + input[sample - CHANNELS]
        + original * 5.0
        + input[sample + CHANNELS]
        + input[sample - row_stride - CHANNELS]
        + input[sample - row_stride]
        + input[sample - row_stride + CHANNELS])
        / 13.0;
    output[sample] = alpha.mul_add(original - smooth, smooth);
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn filter_block<const CHANNELS: usize, const ACTIVE: usize>(
    input: &[f32],
    output: &mut [f32],
    row_stride: usize,
    sample: usize,
    alpha: f32,
) {
    // SAFETY: filter_rows admits this block only for interior rows and pixels.
    let (below_left, below_mid, below_right) = unsafe {
        (
            load_f32(input, sample + row_stride - CHANNELS),
            load_f32(input, sample + row_stride),
            load_f32(input, sample + row_stride + CHANNELS),
        )
    };
    // SAFETY: filter_rows admits this block only for interior rows and pixels.
    let (center_left, original, center_right) = unsafe {
        (
            load_f32(input, sample - CHANNELS),
            load_f32(input, sample),
            load_f32(input, sample + CHANNELS),
        )
    };
    // SAFETY: filter_rows admits this block only for interior rows and pixels.
    let (above_left, above_mid, above_right) = unsafe {
        (
            load_f32(input, sample - row_stride - CHANNELS),
            load_f32(input, sample - row_stride),
            load_f32(input, sample - row_stride + CHANNELS),
        )
    };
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
    let inactive = inactive_lanes::<CHANNELS, ACTIVE>(sample);
    let value = { arch::_mm512_mask_mov_ps(value, inactive, original) };
    // SAFETY: filter_rows validates sixteen interior output samples.
    unsafe { arch::_mm512_storeu_ps(output.as_mut_ptr().add(sample), value) };
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[inline]
fn inactive_lanes<const CHANNELS: usize, const ACTIVE: usize>(sample: usize) -> u16 {
    let mut mask = 0u16;
    for lane in 0..LANES {
        if (sample + lane) % CHANNELS >= ACTIVE {
            mask |= 1 << lane;
        }
    }
    mask
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn load_f32(input: &[f32], sample: usize) -> arch::__m512 {
    // SAFETY: filter_block validates the full sixteen-sample source window.
    unsafe { arch::_mm512_loadu_ps(input.as_ptr().add(sample)) }
}
