//! Original serial single and clone-once ordered writes for `ImageI32`.

use super::super::super::helpers::put_pixel::{
    self as helpers, BatchInput, PixelInput, PixelWrite,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Rgba};

pub(crate) type Input = crate::raster::RgbaImage;
pub(crate) type Kernel<'a> = PixelInput<'a, Rgba<u8>>;
pub(crate) type BatchKernel<'a> = BatchInput<'a, Rgba<u8>>;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare(input: &Input, write: PixelWrite) -> Kernel<'_> {
    PixelInput {
        image: input,
        write,
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare_batch<'a>(input: &'a Input, ops: &'a [PipelineOp]) -> BatchKernel<'a> {
    BatchInput { image: input, ops }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    let color = input.write.color;
    Ok(DynamicImage::ImageI32(helpers::write(
        input,
        Rgba([color.0, color.1, color.2, color.3]),
    )?))
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn execute_value_at(
    input: &mut Input,
    pixel_index: usize,
    bytes: [u8; 4],
) -> Result<(), PilError> {
    super::super::super::helpers::put_pixel::write_native_bytes(input.as_mut(), pixel_index, &bytes)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute_batch(input: BatchKernel<'_>) -> Result<DynamicImage, PilError> {
    helpers::write_batch(input, |color| Rgba([color.0, color.1, color.2, color.3]))
        .map(DynamicImage::ImageI32)
}
