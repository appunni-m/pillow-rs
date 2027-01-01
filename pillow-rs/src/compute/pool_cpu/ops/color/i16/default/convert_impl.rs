//! Direct conversions from native-endian unsigned 16-bit samples.

use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Luma, Mode};

type Samples = ImageBuffer<Luma<u16>, Vec<u16>>;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &Samples,
    dither: Option<&crate::pipeline::DitherMethod>,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::gray_stream_to_binary(
        source.width(),
        source.height(),
        source.as_raw().iter().copied().map(
            crate::compute::pool_cpu::ops::color::helpers::convert::binary::clip_luma16_sample,
        ),
        dither,
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(source: &Samples, target: Mode) -> Result<DynamicImage, PilError> {
    if target == Mode::ImageLab8 {
        return crate::compute::pool_cpu::ops::color::helpers::convert::lab_target::execute(
            source.width(),
            source.height(),
            source.pixels().map(|pixel| {
                [crate::compute::pool_cpu::ops::color::helpers::convert::luma16::clip(pixel[0]); 3]
            }),
        );
    }
    crate::compute::pool_cpu::ops::color::helpers::convert::luma16::execute_mode(source, target)
}
