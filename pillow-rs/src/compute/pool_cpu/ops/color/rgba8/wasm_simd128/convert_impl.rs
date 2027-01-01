//! WebAssembly SIMD128 RGBA8-to-Luma8 Convert route.

use crate::compute::pool_cpu::ops::grayscale::rgba8::default::grayscale_impl;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageRgbPremultiplied8 {
        return super::premultiply_impl::execute(source);
    }
    if target == Mode::ImageRgb8 {
        let (output, blocks, allocation) = crate::compute::pool_cpu::ops::color::helpers::convert::four_byte_layout::wasm_simd128::execute(source, "RGBA")?;
        crate::compute::record_pipeline_operation_vector_blocks(blocks);
        crate::compute::record_pipeline_operation_scalar_tail(
            (source.as_raw().len() / 4 % 4) as u64,
        );
        crate::compute::record_pipeline_operation_path(if blocks == 0 {
            "scalar-control"
        } else {
            "wasm-simd128-rgba-to-rgb"
        });
        crate::compute::record_pipeline_allocation(allocation);
        return Ok(DynamicImage::ImageRgb8(output));
    }
    if target != Mode::ImageLuma8 {
        return super::super::helpers::vector::execute(source, target);
    }
    luma8(source)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn luma8(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let kernel = grayscale_impl::prepare(source)?;
    let output =
        crate::compute::pool_cpu::ops::grayscale::rgba8::wasm_simd128::grayscale_impl::execute(
            kernel,
        );
    let output = crate::compute::pool_cpu::ops::grayscale::helpers::luma::vector_output(
        source.width(),
        source.height(),
        output,
        "vector",
    )?;
    Ok(DynamicImage::ImageLuma8(output))
}
