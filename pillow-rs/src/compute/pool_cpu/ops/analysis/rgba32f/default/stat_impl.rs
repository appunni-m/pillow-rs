//! NO_PILLOW_SUPPORT: Stat uses the CoreOnly 256-bin Histogram contract.
use crate::compute::pool_cpu::ops::analysis::helpers::stat::{self, StatOutput, StatRequest};
use crate::error::PilError;
use crate::raster::Rgba32FImage;

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn execute(
    _image: &Rgba32FImage,
    request: StatRequest<'_>,
) -> Result<StatOutput, PilError> {
    stat::histogram(request)
}
