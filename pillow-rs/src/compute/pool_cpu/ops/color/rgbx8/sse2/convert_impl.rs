//! Direct RGBX targets selected by the SSE2 architecture context.

use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    match target {
        Mode::ImageLuma8 => luma8(source),
        Mode::ImageRgb8 => {
            let (output, blocks, allocation) = crate::compute::pool_cpu::ops::color::helpers::convert::four_byte_layout::sse2::execute(source, "RGBX")?;
            crate::compute::record_pipeline_operation_vector_blocks(blocks);
            crate::compute::record_pipeline_operation_scalar_tail(
                (source.as_raw().len() / 4 % 4) as u64,
            );
            crate::compute::record_pipeline_operation_path(if blocks == 0 {
                "scalar-control"
            } else {
                "sse2-rgba-to-rgb"
            });
            crate::compute::record_pipeline_allocation(allocation);
            Ok(DynamicImage::ImageRgb8(output))
        }
        _ => super::super::helpers::vector::execute(source, target),
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
fn luma8(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let kernel =
        crate::compute::pool_cpu::ops::grayscale::rgbx8::default::grayscale_impl::prepare(source)?;
    let output =
        crate::compute::pool_cpu::ops::grayscale::rgbx8::sse2::grayscale_impl::execute(kernel);
    let output = crate::compute::pool_cpu::ops::grayscale::helpers::luma::vector_output(
        source.width(),
        source.height(),
        output,
        "vector",
    )?;
    Ok(DynamicImage::ImageLuma8(output))
}
