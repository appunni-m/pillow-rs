//! RGBA radius-seven GaussianBlur orchestration for AVX-512F.

use super::gaussian_blur_radius_seven::Avx512FKernel;
use crate::compute::ExecutionContext;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter::rgba8) fn execute_gaussian_blur_radius_seven(
    image: &RgbaImage,
    sigma: f32,
    context: &ExecutionContext,
) -> Result<DynamicImage, PilError> {
    super::super::helpers::execute_radius_seven::<Avx512FKernel>(
        image,
        sigma,
        context,
        "avx512f-transpose",
    )
}
