//! Direct destination strategies from native RGBA32F samples.

use crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::HighDepthPixel;
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, ImageBuffer, Mode, Rgba};

type Source = ImageBuffer<Rgba<f32>, Vec<f32>>;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &Source,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::execute_binary(
        source, dither,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(source: &Source, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source.pixels().map(|pixel| {
                let rgba = pixel.rgba8();
                [rgba[0], rgba[1], rgba[2]]
            }),
        );
    }
    if crate::compute::pool_cpu::ops::color::helpers::convert::luma16::is_luma16_target(target) {
        return crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::execute_i16(
            source, target,
        );
    }
    if target == Mode::ImageLuma8 {
        let kernel =
            crate::compute::pool_cpu::ops::grayscale::rgba32f::default::grayscale_impl::prepare(
                source,
            )?;
        let output =
            crate::compute::pool_cpu::ops::grayscale::rgba32f::default::grayscale_impl::execute(
                kernel,
            )?;
        return Ok(DynamicImage::ImageLuma8(output));
    }
    crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::execute(source, target)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &Source,
    target: Mode,
    dither: Option<DitherMethod>,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::high_depth::execute_palette_target(
        source, target, dither,
    )
}
