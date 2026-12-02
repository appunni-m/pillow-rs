//! Shared scalar sampling kernel parameterized by the selected arithmetic policy.

use crate::compute::pool_cpu::ops::transform::helpers::{arithmetic::Arithmetic, byte, scalar};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::pipeline::{ResampleFilter, TransformMethod};
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute<A: Arithmetic>(
    arithmetic: A,
    input: &DynamicImage,
    request: TransformRequest<'_>,
) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageF32(source) = input else {
        return Err(PilError::InternalError(
            "Transform F source identity mismatch".into(),
        ));
    };
    let dimensions = source.dimensions();
    let bytes = if matches!(request.filter, ResampleFilter::Nearest) {
        byte::execute::<4, true, false>(input, request, byte::AffineNearestKernel::Generic)?
    } else {
        match request.method {
            TransformMethod::Affine => scalar::transform_affine_f32(
                source.as_raw(),
                dimensions,
                request.width,
                request.height,
                request.data,
                &request.filter,
                request.fill,
            )?,
            TransformMethod::Perspective | TransformMethod::Quad => {
                scalar::transform_projective_scalar32::<true, A>(
                    arithmetic,
                    source.as_raw(),
                    dimensions,
                    request.width,
                    request.height,
                    request.data,
                    &request.filter,
                    request.fill,
                    request.fill_is_none,
                    matches!(request.method, TransformMethod::Quad),
                )?
            }
            TransformMethod::Mesh => scalar::transform_mesh_scalar32::<true, A>(
                arithmetic,
                source.as_raw(),
                dimensions,
                request.width,
                request.height,
                request.data,
                request.fill,
                request.fill_is_none,
                &request.filter,
            )?,
        }
    };
    let output = RgbaImage::from_raw(request.width, request.height, bytes).ok_or_else(|| {
        PilError::InternalError("Transform F output buffer shape mismatch".into())
    })?;
    Ok(DynamicImage::ImageF32(output))
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_into<A: Arithmetic>(
    arithmetic: A,
    input: &DynamicImage,
    request: TransformRequest<'_>,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    let (DynamicImage::ImageF32(source), DynamicImage::ImageF32(_)) = (input, &*output) else {
        return Err(PilError::InternalError(
            "Transform F destination mode mismatch".into(),
        ));
    };
    if matches!(request.method, TransformMethod::Mesh) {
        return Err(PilError::InternalError(
            "Transform MESH must use the record accumulator".into(),
        ));
    }
    let destination = output.as_bytes_mut().ok_or_else(|| {
        PilError::InternalError("Transform F destination storage mismatch".into())
    })?;
    if matches!(request.filter, ResampleFilter::Nearest) {
        return byte::execute_into::<4, true, false>(
            input,
            request,
            byte::AffineNearestKernel::Generic,
            destination,
        );
    }
    match request.method {
        TransformMethod::Affine => scalar::transform_affine_f32_into(
            source.as_raw(),
            source.dimensions(),
            request.width,
            request.height,
            request.data,
            &request.filter,
            request.fill,
            destination,
        ),
        TransformMethod::Perspective | TransformMethod::Quad => {
            scalar::transform_projective_scalar32_into::<true, A>(
                arithmetic,
                source.as_raw(),
                source.dimensions(),
                request.width,
                request.height,
                request.data,
                &request.filter,
                request.fill,
                request.fill_is_none,
                matches!(request.method, TransformMethod::Quad),
                destination,
            )
        }
        TransformMethod::Mesh => unreachable!(),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity<A: Arithmetic>(
    arithmetic: A,
    input: &DynamicImage,
    request: TransformRequest<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    let (DynamicImage::ImageF32(source), DynamicImage::ImageF32(_)) = (input, &*output) else {
        return Err(PilError::InternalError(
            "Transform F destination mode mismatch".into(),
        ));
    };
    if matches!(request.method, TransformMethod::Mesh) {
        return Err(PilError::InternalError(
            "Transform MESH must use the record accumulator".into(),
        ));
    }
    let destination = output.as_bytes_mut().ok_or_else(|| {
        PilError::InternalError("Transform F destination storage mismatch".into())
    })?;
    if matches!(request.filter, ResampleFilter::Nearest) {
        return byte::execute_into_with_validity::<4, true, false>(
            input,
            request,
            byte::AffineNearestKernel::Generic,
            destination,
            Some(validity),
        );
    }
    match request.method {
        TransformMethod::Affine => scalar::transform_affine_f32_into_with_validity(
            source.as_raw(),
            source.dimensions(),
            request.width,
            request.height,
            request.data,
            &request.filter,
            request.fill,
            destination,
            validity,
        ),
        TransformMethod::Perspective | TransformMethod::Quad => {
            scalar::transform_projective_scalar32_into_with_validity::<true, A>(
                arithmetic,
                source.as_raw(),
                source.dimensions(),
                request.width,
                request.height,
                request.data,
                &request.filter,
                request.fill,
                request.fill_is_none,
                matches!(request.method, TransformMethod::Quad),
                destination,
                validity,
            )
        }
        TransformMethod::Mesh => unreachable!(),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record<A: Arithmetic>(
    arithmetic: A,
    input: &DynamicImage,
    output: &mut DynamicImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
) -> Result<(), PilError> {
    let (DynamicImage::ImageF32(source), DynamicImage::ImageF32(_)) = (input, &*output) else {
        return Err(PilError::InternalError(
            "Transform F MESH mode mismatch".into(),
        ));
    };
    let output = output.as_bytes_mut().ok_or_else(|| {
        PilError::InternalError("Transform F MESH output storage mismatch".into())
    })?;
    scalar::transform_mesh_scalar32_record_with_coefficients::<true, A>(
        arithmetic,
        source.as_raw(),
        source.width(),
        source.height(),
        f64::from(source.width()),
        f64::from(source.height()),
        request.width,
        request.height,
        box_coordinates,
        coefficients,
        output,
        request.fill_is_none,
        &request.filter,
    );
    Ok(())
}
