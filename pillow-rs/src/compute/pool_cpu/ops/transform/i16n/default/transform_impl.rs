//! Native u16 Transform implementation for exact mode ImageI16N.

use crate::compute::pool_cpu::ops::transform::helpers::luma16::{self, ByteOrder};
use crate::compute::pool_cpu::ops::transform::helpers::luma16_mode_default_into;
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Luma};

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
// Scope: exact I;16N u16 carrier enters the Default Transform kernel.
pub(crate) fn execute(
    source: &ImageBuffer<Luma<u16>, Vec<u16>>,
    request: TransformRequest<'_>,
) -> Result<DynamicImage, PilError> {
    let samples = luma16::execute(
        source.as_raw(),
        source.dimensions(),
        request,
        ByteOrder::Native,
    )?;
    let output =
        ImageBuffer::from_raw(request.width, request.height, samples).ok_or_else(|| {
            PilError::InternalError("Transform I;16 output buffer shape mismatch".into())
        })?;
    Ok(DynamicImage::ImageI16N(output))
}

luma16_mode_default_into!(ImageI16N, Native, "I;16N");

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    source: &ImageBuffer<Luma<u16>, Vec<u16>>,
    destination: &mut ImageBuffer<Luma<u16>, Vec<u16>>,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    source_scratch: &mut Vec<u8>,
    output_plane: &mut Option<Vec<u8>>,
) -> Result<(), PilError> {
    luma16::apply_mesh_record(
        source.as_raw(),
        destination.as_mut(),
        source.dimensions(),
        request,
        ByteOrder::Native,
        box_coordinates,
        coefficients,
        source_scratch,
        output_plane,
    )
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn finish_mesh(
    destination: &mut ImageBuffer<Luma<u16>, Vec<u16>>,
    output_plane: Option<&[u8]>,
) -> Result<(), PilError> {
    luma16::finish_mesh_records(destination.as_mut(), ByteOrder::Native, output_plane)
}
