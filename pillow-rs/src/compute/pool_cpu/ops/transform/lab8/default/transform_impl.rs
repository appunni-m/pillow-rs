//! Default Transform implementation for exact mode ImageLab8.

use crate::compute::pool_cpu::ops::transform::helpers::{byte, projective};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

/// Pillow's Geometry path transforms the stored LAB channels directly, just
/// like its other three-band byte images.
// TODO(pillow-rs#3ptb): Add public LAB Transform cases for affine, filtered,
// fill, and mesh routes after Stage 5 source review closes.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    request: TransformRequest<'_>,
) -> Result<DynamicImage, PilError> {
    let output = byte::execute::<3, false, false>(
        source.as_raw(),
        source.dimensions(),
        request,
        byte::AffineNearestKernel::Generic,
    )?;
    let image = RgbImage::from_raw(request.width, request.height, output).ok_or_else(|| {
        PilError::InternalError("transform ImageLab8 output buffer shape mismatch".into())
    })?;
    Ok(DynamicImage::ImageLab8(image))
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_into(
    input: &RgbImage,
    request: TransformRequest<'_>,
    output: &mut RgbImage,
) -> Result<(), PilError> {
    byte::execute_into::<3, false, false>(
        input.as_raw(),
        input.dimensions(),
        request,
        byte::AffineNearestKernel::Generic,
        output.as_mut(),
    )?;
    Ok(())
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    input: &RgbImage,
    request: TransformRequest<'_>,
    output: &mut RgbImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    byte::execute_into_with_validity::<3, false, false>(
        input.as_raw(),
        input.dimensions(),
        request,
        byte::AffineNearestKernel::Generic,
        output.as_mut(),
        Some(validity),
    )?;
    Ok(())
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    input: &RgbImage,
    output: &mut RgbImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    source_scratch: &mut Vec<u8>,
) -> Result<(), PilError> {
    let dimensions = input.dimensions();
    source_scratch.clear();
    source_scratch.extend_from_slice(input.as_raw());
    projective::transform_mesh_record_with_coefficients(
        source_scratch,
        dimensions,
        (request.width, request.height),
        box_coordinates,
        coefficients,
        output.as_mut(),
        3,
        request.filter,
        request.fill_is_none,
    )
}
