//! Serial Default Rotate implementation for exact mode ImageRgbPremultiplied8.

use super::super::ops::Input;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(input: &Input, request: RotateRequest) -> Result<Input, PilError> {
    crate::compute::pool_cpu::ops::rotate::helpers::byte::execute::<
        crate::raster::Rgba<u8>,
        4,
        false,
        false,
        false,
        true,
    >(input, request)
}
