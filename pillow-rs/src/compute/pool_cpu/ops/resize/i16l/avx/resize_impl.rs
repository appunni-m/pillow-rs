use crate::error::PilError;
use crate::pipeline::ResampleFilter;
use crate::raster::{ImageBuffer, Luma};

// TODO(pillow-rs#3ptb): verify ImageI16L AVX and AVX-FMA outputs in the frozen
// CPU parity matrix.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &ImageBuffer<Luma<u16>, Vec<u16>>,
    width: u32,
    height: u32,
    filter: ResampleFilter,
) -> Result<ImageBuffer<Luma<u16>, Vec<u16>>, PilError> {
    super::super::super::helpers::luma16_vector::resize::<false>(input, width, height, filter)
}
