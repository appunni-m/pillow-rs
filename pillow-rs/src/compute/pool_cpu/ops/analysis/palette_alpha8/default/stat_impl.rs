use crate::compute::pool_cpu::ops::analysis::helpers::stat::{self, StatOutput, StatRequest};
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    _image: &GrayAlphaImage,
    request: StatRequest<'_>,
) -> Result<StatOutput, PilError> {
    stat::histogram(request)
}
