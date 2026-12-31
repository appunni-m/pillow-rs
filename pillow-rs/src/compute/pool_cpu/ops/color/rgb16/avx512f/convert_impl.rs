//! AVX-512F strategies for native RGB16 conversions.

#![allow(unsafe_code)] // Exact-mode support and capability are checked before the shared leaf.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::color::helpers::convert::binary::avx512f::high_depth;
use crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::HighDepthPixel;
use crate::compute::pool_cpu::ops::color::helpers::convert::high_depth_avx512f;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Mode, Rgb};

type Source = ImageBuffer<Rgb<u16>, Vec<u16>>;
type Rgb32FBuffer = ImageBuffer<Rgb<f32>, Vec<f32>>;

const PIXELS_PER_BLOCK: usize = high_depth_avx512f::SAMPLES_PER_BLOCK;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &Source,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    high_depth::execute_rgb16(source, selection)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_rgb32f(
    source: &Source,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), 6)?;
    let pixels = dimensions.total_pixels();
    let sample_count = pixels
        .checked_mul(3)
        .ok_or_else(|| PilError::DimensionError("RGB16 sample count overflow".into()))?;
    if target != Mode::ImageRgb32F
        || pixels < PIXELS_PER_BLOCK
        || source.as_raw().len() != sample_count
    {
        return Err(PilError::InternalError(
            "RGB16 AVX-512F source or target layout is invalid".into(),
        ));
    }
    high_depth_avx512f::validate_convert_selection(
        &selection,
        Mode::ImageRgb16,
        Mode::ImageRgb32F,
        6,
    )?;

    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let vector_samples = vector_pixels * 3;
    let mut output = Rgb32FBuffer::try_new(source.width(), source.height())?;
    // SAFETY: the exact mode guard, host checks, checked dimensions, and
    // sixteen-pixel prefix establish equal non-overlapping sample slices.
    unsafe {
        high_depth_avx512f::normalize_u16_to_f32(
            &source.as_raw()[..vector_samples],
            &mut output.as_mut()[..vector_samples],
        )
    };
    for (destination, pixel) in output
        .pixels_mut()
        .skip(vector_pixels)
        .zip(source.pixels().skip(vector_pixels))
    {
        *destination = pixel.rgb32f();
    }

    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    Ok(DynamicImage::ImageRgb32F(output))
}
