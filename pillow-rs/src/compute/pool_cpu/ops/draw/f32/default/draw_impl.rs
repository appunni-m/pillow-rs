use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{ImageBuffer, Rgba};

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &ImageBuffer<Rgba<u8>, Vec<u8>>,
    ops: &[PipelineOp],
) -> Result<ImageBuffer<Rgba<u8>, Vec<u8>>, PilError> {
    super::super::super::helpers::execute_float_buffer::<Rgba<u8>, 4, 0>(image, ops)
}
