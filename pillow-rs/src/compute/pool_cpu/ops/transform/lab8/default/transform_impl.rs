//! Default Transform implementation for exact mode ImageLab8.

use crate::compute::pool_cpu::ops::transform::helpers::{byte, projective};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::raster::{DynamicImage, GenericImageView, RgbImage};

/// Pillow's Geometry path transforms the stored LAB channels directly, just
/// like its other three-band byte images.
// TODO(pillow-rs#3ptb): Add public LAB Transform cases for affine, filtered,
// fill, and mesh routes after Stage 5 source review closes.
// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &DynamicImage,
    request: TransformRequest<'_>,
) -> Result<DynamicImage, PilError> {
    let output =
        byte::execute::<3, false, false>(input, request, byte::AffineNearestKernel::Generic)?;
    let image = RgbImage::from_raw(request.width, request.height, output).ok_or_else(|| {
        PilError::InternalError("transform ImageLab8 output buffer shape mismatch".into())
    })?;
    Ok(DynamicImage::ImageLab8(image))
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn execute_into(
    input: &DynamicImage,
    request: TransformRequest<'_>,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    let destination = lab_output_bytes_mut(output)?;
    byte::execute_into::<3, false, false>(
        input,
        request,
        byte::AffineNearestKernel::Generic,
        destination,
    )?;
    Ok(())
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    input: &DynamicImage,
    request: TransformRequest<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    let destination = lab_output_bytes_mut(output)?;
    byte::execute_into_with_validity::<3, false, false>(
        input,
        request,
        byte::AffineNearestKernel::Generic,
        destination,
        Some(validity),
    )?;
    Ok(())
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    input: &DynamicImage,
    output: &mut DynamicImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    source_scratch: &mut Vec<u8>,
) -> Result<(), PilError> {
    if !matches!(input, DynamicImage::ImageLab8(_)) {
        return Err(PilError::InternalError(
            "Transform ImageLab8 source mode mismatch".into(),
        ));
    }
    let dimensions = input.dimensions();
    source_scratch.clear();
    source_scratch.extend_from_slice(input.as_bytes());
    projective::transform_mesh_record_with_coefficients(
        source_scratch,
        dimensions,
        (request.width, request.height),
        box_coordinates,
        coefficients,
        lab_output_bytes_mut(output)?,
        3,
        request.filter,
        request.fill_is_none,
    )
}

fn lab_output_bytes_mut(output: &mut DynamicImage) -> Result<&mut [u8], PilError> {
    let DynamicImage::ImageLab8(image) = output else {
        return Err(PilError::InternalError(
            "Transform ImageLab8 destination mode mismatch".into(),
        ));
    };
    Ok(image.as_mut())
}
