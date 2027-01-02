//! Serial Default Rotate implementation for exact mode ImageI16N.

use super::super::ops::Input;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-02/rotate-i16-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(input: &Input, request: RotateRequest) -> Result<Input, PilError> {
    crate::compute::pool_cpu::ops::rotate::helpers::i16::execute::<
        { cfg!(target_endian = "big") },
        false,
    >(input, request)
}
