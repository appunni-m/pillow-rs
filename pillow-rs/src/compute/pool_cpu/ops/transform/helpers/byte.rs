//! Shared raw-lane sampling for byte and four-byte scalar Transform carriers.

use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::compute::pool_cpu::ops::transform::helpers::{affine, alpha, projective};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::pipeline::{ResampleFilter, TransformMethod};

#[derive(Clone, Copy)]
pub(crate) enum AffineNearestKernel {
    Generic,
    Luma,
    LumaAlpha,
    Rgb,
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute<
    const CHANNELS: usize,
    const FORCE_AFFINE_NEAREST: bool,
    const ALPHA: bool,
>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    nearest_kernel: AffineNearestKernel,
) -> Result<Vec<u8>, PilError> {
    let output_len = usize::try_from(request.width)
        .ok()
        .and_then(|width| {
            usize::try_from(request.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(CHANNELS))
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    let mut output = try_filled_buffer(output_len, 0)?;
    execute_into_raw::<CHANNELS, FORCE_AFFINE_NEAREST, ALPHA>(
        source,
        source_dimensions,
        request,
        nearest_kernel,
        &mut output,
        None,
    )?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_into<
    const CHANNELS: usize,
    const FORCE_AFFINE_NEAREST: bool,
    const ALPHA: bool,
>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    nearest_kernel: AffineNearestKernel,
    output: &mut [u8],
) -> Result<(), PilError> {
    execute_into_raw::<CHANNELS, FORCE_AFFINE_NEAREST, ALPHA>(
        source,
        source_dimensions,
        request,
        nearest_kernel,
        output,
        None,
    )
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_into_raw<const CHANNELS: usize, const FORCE_AFFINE_NEAREST: bool, const ALPHA: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    nearest_kernel: AffineNearestKernel,
    output: &mut [u8],
    validity: Option<&mut [u8]>,
) -> Result<(), PilError> {
    let expected = usize::try_from(request.width)
        .ok()
        .and_then(|width| {
            usize::try_from(request.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(CHANNELS))
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    if output.len() != expected {
        return Err(PilError::InternalError(
            "Transform byte destination buffer shape mismatch".into(),
        ));
    }
    match request.method {
        TransformMethod::Affine => execute_affine_into::<CHANNELS, FORCE_AFFINE_NEAREST, ALPHA>(
            source,
            source_dimensions,
            request,
            nearest_kernel,
            output,
            validity,
        ),
        TransformMethod::Perspective | TransformMethod::Quad => {
            execute_projective_into::<CHANNELS, ALPHA>(
                source,
                source_dimensions,
                request,
                output,
                validity,
            )
        }
        TransformMethod::Mesh if validity.is_some() => Err(PilError::InternalError(
            "Transform MESH validity is reported by its record accumulator".into(),
        )),
        TransformMethod::Mesh => {
            execute_mesh_into::<CHANNELS, ALPHA>(source, source_dimensions, request, output)
        }
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity<
    const CHANNELS: usize,
    const FORCE_AFFINE_NEAREST: bool,
    const ALPHA: bool,
>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    nearest_kernel: AffineNearestKernel,
    output: &mut [u8],
    validity: Option<&mut [u8]>,
) -> Result<(), PilError> {
    execute_into_raw::<CHANNELS, FORCE_AFFINE_NEAREST, ALPHA>(
        source,
        source_dimensions,
        request,
        nearest_kernel,
        output,
        validity,
    )
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_affine_into<const CHANNELS: usize, const FORCE_NEAREST: bool, const ALPHA: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    nearest_kernel: AffineNearestKernel,
    output: &mut [u8],
    validity: Option<&mut [u8]>,
) -> Result<(), PilError> {
    let mut validity = validity;
    let dimensions = source_dimensions;
    let affine = [
        request.data[0],
        request.data[1],
        request.data[2],
        request.data[3],
        request.data[4],
        request.data[5],
    ];
    let nearest = FORCE_NEAREST || matches!(request.filter, ResampleFilter::Nearest);
    if let Some(validity) = validity.as_ref()
        && validity.len() != output.len() / CHANNELS
    {
        return Err(PilError::InternalError(
            "Transform affine validity buffer shape mismatch".into(),
        ));
    }
    if nearest
        && affine_nearest_into(
            nearest_kernel,
            source,
            dimensions,
            request,
            affine,
            output,
            &mut validity,
        )?
    {
        return Ok(());
    }
    let premultiplied;
    let source = if ALPHA && !nearest {
        premultiplied = alpha::premultiply(source, CHANNELS)?;
        premultiplied.as_slice()
    } else {
        source
    };
    affine::transform_affine_generic_into_with_validity(
        source,
        dimensions,
        request.width,
        request.height,
        affine[0],
        affine[1],
        affine[2],
        affine[3],
        affine[4],
        affine[5],
        request.fill,
        CHANNELS,
        nearest,
        matches!(request.filter, ResampleFilter::Bicubic),
        output,
        validity,
    )?;
    if ALPHA && !nearest {
        alpha::unpremultiply(output, CHANNELS);
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn affine_nearest_into(
    kernel: AffineNearestKernel,
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    affine: [f64; 6],
    output: &mut [u8],
    validity: &mut Option<&mut [u8]>,
) -> Result<bool, PilError> {
    match kernel {
        AffineNearestKernel::Generic => Ok(false),
        AffineNearestKernel::Luma => affine::transform_affine_luma_nearest_into(
            source,
            source_dimensions,
            request.width,
            request.height,
            affine,
            request.fill,
            output,
            validity.as_deref_mut(),
        ),
        AffineNearestKernel::LumaAlpha => affine::transform_affine_luma_alpha_nearest_into(
            source,
            source_dimensions,
            request.width,
            request.height,
            affine,
            request.fill,
            output,
            validity.as_deref_mut(),
        ),
        AffineNearestKernel::Rgb => affine::transform_affine_rgb_nearest_into(
            source,
            source_dimensions,
            request.width,
            request.height,
            affine,
            request.fill,
            output,
            validity.as_deref_mut(),
        ),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_projective_into<const CHANNELS: usize, const ALPHA: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    output: &mut [u8],
    validity: Option<&mut [u8]>,
) -> Result<(), PilError> {
    let nearest = matches!(request.filter, ResampleFilter::Nearest);
    let premultiplied;
    let source = if ALPHA && !nearest {
        premultiplied = alpha::premultiply(source, CHANNELS)?;
        premultiplied.as_slice()
    } else {
        source
    };
    projective::transform_projective_generic_into_with_validity(
        source,
        source_dimensions,
        request.width,
        request.height,
        request.data,
        &request.filter,
        request.fill,
        CHANNELS,
        matches!(request.method, TransformMethod::Quad),
        output,
        validity,
    )?;
    if ALPHA && !nearest {
        alpha::unpremultiply(output, CHANNELS);
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn execute_mesh_into<const CHANNELS: usize, const ALPHA: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    request: TransformRequest<'_>,
    output: &mut [u8],
) -> Result<(), PilError> {
    let nearest = matches!(request.filter, ResampleFilter::Nearest);
    let premultiplied;
    let source = if ALPHA && !nearest {
        premultiplied = alpha::premultiply(source, CHANNELS)?;
        premultiplied.as_slice()
    } else {
        source
    };
    projective::transform_mesh_with_filter_into(
        source,
        source_dimensions,
        request.width,
        request.height,
        request.data,
        request.fill,
        CHANNELS,
        request.filter,
        request.fill_is_none,
        output,
    )?;
    if ALPHA && !nearest {
        alpha::unpremultiply(output, CHANNELS);
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record<const CHANNELS: usize, const ALPHA: bool>(
    raw: &[u8],
    source_dimensions: (u32, u32),
    output: &mut [u8],
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    source_scratch: &mut Vec<u8>,
) -> Result<(), PilError> {
    let source = if ALPHA && !matches!(request.filter, ResampleFilter::Nearest) {
        alpha::premultiply_into(raw, CHANNELS, source_scratch)?;
        source_scratch.as_slice()
    } else {
        raw
    };
    projective::transform_mesh_record_with_coefficients(
        source,
        source_dimensions,
        (request.width, request.height),
        box_coordinates,
        coefficients,
        output,
        CHANNELS,
        request.filter,
        request.fill_is_none,
    )
}
