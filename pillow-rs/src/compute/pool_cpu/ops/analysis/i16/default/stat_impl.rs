use crate::compute::pool_cpu::ops::analysis::helpers::get_data::Luma16Image;
use crate::compute::pool_cpu::ops::analysis::helpers::stat::{self, StatOutput, StatRequest};
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    _image: &Luma16Image,
    request: StatRequest<'_>,
) -> Result<StatOutput, PilError> {
    stat::histogram(request)
}
