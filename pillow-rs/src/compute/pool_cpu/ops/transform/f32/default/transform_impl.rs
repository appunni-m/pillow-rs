//! Portable arithmetic binding for the shared ImageF32 Transform kernel.

use super::super::helpers::scalar_transform;
use crate::compute::pool_cpu::ops::transform::helpers::arithmetic::PortableArithmetic;
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &DynamicImage,
    request: TransformRequest<'_>,
) -> Result<DynamicImage, PilError> {
    scalar_transform::execute::<PortableArithmetic>(PortableArithmetic, input, request)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_into(
    input: &DynamicImage,
    request: TransformRequest<'_>,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    scalar_transform::execute_into::<PortableArithmetic>(PortableArithmetic, input, request, output)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    input: &DynamicImage,
    request: TransformRequest<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    scalar_transform::execute_into_with_validity::<PortableArithmetic>(
        PortableArithmetic,
        input,
        request,
        output,
        validity,
    )
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    input: &DynamicImage,
    output: &mut DynamicImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
) -> Result<(), PilError> {
    scalar_transform::apply_mesh_record::<PortableArithmetic>(
        PortableArithmetic,
        input,
        output,
        request,
        box_coordinates,
        coefficients,
    )
}
