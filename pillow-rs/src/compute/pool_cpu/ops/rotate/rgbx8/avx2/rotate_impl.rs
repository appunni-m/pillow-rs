use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &super::super::ops::Input,
    request: RotateRequest,
) -> Result<super::super::ops::Input, PilError> {
    crate::compute::pool_cpu::ops::rotate::helpers::vector::execute::<
        crate::raster::Rgba<u8>,
        4,
        false,
        false,
    >(input, request)
}
