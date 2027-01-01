//! SSSE3 RGBA-to-RGB conversion for the exact RGBA8 source mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute_rgb(
    source: &RgbaImage,
    mode: &'static str,
) -> Result<DynamicImage, PilError> {
    let (output, blocks, allocation) =
        crate::compute::pool_cpu::ops::color::helpers::convert::four_byte_layout::ssse3::execute(
            source, mode,
        )?;
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail((source.as_raw().len() / 4 % 16) as u64);
    crate::compute::record_pipeline_operation_path(if blocks == 0 {
        "scalar-control"
    } else {
        "ssse3-to-rgb"
    });
    crate::compute::record_pipeline_allocation(allocation);
    Ok(DynamicImage::ImageRgb8(output))
}

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "ssse3",
    not(target_feature = "avx2")
))]
// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
pub(crate) fn execute_luma(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let kernel =
        crate::compute::pool_cpu::ops::grayscale::rgba8::default::grayscale_impl::prepare(source)?;
    let output =
        crate::compute::pool_cpu::ops::grayscale::rgba8::ssse3::grayscale_impl::execute(kernel);
    let output = crate::compute::pool_cpu::ops::grayscale::helpers::luma::vector_output(
        source.width(),
        source.height(),
        output,
        "vector",
    )?;
    Ok(DynamicImage::ImageLuma8(output))
}
