//! Typed I32 affine and projective Transform with AVX-512F dword gathers.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::sample::avx512f_gather;
use crate::compute::pool_cpu::ops::rotate::helpers::vector_interpolation::{
    self, LANES, RotateSample,
};
use crate::compute::pool_cpu::ops::transform::helpers::avx512f::{Avx512FKernel, checked_kernel};
use crate::compute::pool_cpu::ops::transform::helpers::mesh_request;
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::pipeline::{ResampleFilter, TransformMethod};
use crate::raster::{DynamicImage, Mode, RgbaImage};

const GATHER_LANES: usize = 16;

#[derive(Clone, Copy)]
enum I32TransformMap {
    Affine([f64; 6]),
    Perspective([f64; 8]),
    Quad([f64; 8]),
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbaImage,
    request: TransformRequest<'_>,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(selection, request)?;
    let destination = CheckedDims::new(request.width, request.height, 4)?;
    let fill = fill_bytes(request);
    let mut output = Vec::new();
    output
        .try_reserve_exact(destination.total_bytes())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.resize(destination.total_bytes(), 0);
    fill_output(&mut output, fill);
    let kernel = checked_kernel(selection)?;
    if matches!(request.method, TransformMethod::Mesh) {
        let (bbox, coefficients) = mesh_request::record_parameters(request)?;
        apply_mesh_record_with_kernel(&kernel, source, request, bbox, coefficients, &mut output)?;
    } else {
        execute_pixels::<false>(&kernel, source, request, &mut output, &mut [])?;
    }
    let image = RgbaImage::from_raw(request.width, request.height, output).ok_or_else(|| {
        PilError::InternalError("Transform I output buffer shape mismatch".into())
    })?;
    Ok(DynamicImage::ImageI32(image))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute_into(
    source: &RgbaImage,
    request: TransformRequest<'_>,
    output: &mut RgbaImage,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    validate_selection(selection, request)?;
    let kernel = checked_kernel(selection)?;
    if matches!(request.method, TransformMethod::Mesh) {
        let (bbox, coefficients) = mesh_request::record_parameters(request)?;
        apply_mesh_record_with_kernel(
            &kernel,
            source,
            request,
            bbox,
            coefficients,
            output.as_mut(),
        )
    } else {
        execute_pixels::<false>(&kernel, source, request, output.as_mut(), &mut [])
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    source: &RgbaImage,
    request: TransformRequest<'_>,
    output: &mut RgbaImage,
    validity: &mut [u8],
    selection: &StrategySelection,
) -> Result<(), PilError> {
    validate_selection(selection, request)?;
    let kernel = checked_kernel(selection)?;
    execute_pixels::<true>(&kernel, source, request, output.as_mut(), validity)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    source: &RgbaImage,
    request: TransformRequest<'_>,
    output: &mut RgbaImage,
    bbox: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    selection: &StrategySelection,
) -> Result<(), PilError> {
    validate_selection(selection, request)?;
    let (request_bbox, request_coefficients) = mesh_request::record_parameters(request)?;
    let request_clipped = mesh_request::clipped_box(request_bbox, request.width, request.height);
    let record_clipped = mesh_request::clipped_box(bbox, request.width, request.height);
    // Public MESH keeps its integer bbox, while request facts carry f64 values.
    // Compare the clipped rectangles so large i64 coordinates need not round-trip.
    if request_clipped != record_clipped || request_coefficients != coefficients {
        return Err(PilError::InternalError(
            "Transform I MESH record changed after strategy selection".into(),
        ));
    }
    let kernel = checked_kernel(selection)?;
    apply_mesh_record_with_kernel(
        &kernel,
        source,
        request,
        bbox,
        coefficients,
        output.as_mut(),
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_selection(
    selection: &StrategySelection,
    request: TransformRequest<'_>,
) -> Result<(), PilError> {
    let guard = match (request.method, request.filter) {
        (TransformMethod::Affine, ResampleFilter::Nearest) => {
            StrategyGuard::TransformI32AffineNearest {
                minimum_output_width: GATHER_LANES as u32,
            }
        }
        (TransformMethod::Affine, ResampleFilter::Bilinear) => {
            StrategyGuard::TransformI32AffineBilinear {
                minimum_output_width: LANES as u32,
            }
        }
        (TransformMethod::Perspective | TransformMethod::Quad, ResampleFilter::Nearest) => {
            StrategyGuard::TransformI32ProjectiveNearest {
                minimum_output_width: GATHER_LANES as u32,
            }
        }
        (TransformMethod::Perspective | TransformMethod::Quad, ResampleFilter::Bilinear) => {
            StrategyGuard::TransformI32ProjectiveBilinear {
                minimum_output_width: LANES as u32,
            }
        }
        (TransformMethod::Mesh, ResampleFilter::Nearest) => {
            StrategyGuard::TransformI32MeshNearest {
                minimum_record_width: GATHER_LANES as u32,
            }
        }
        (TransformMethod::Mesh, ResampleFilter::Bilinear) => {
            StrategyGuard::TransformI32MeshBilinear {
                minimum_record_width: LANES as u32,
            }
        }
        _ => {
            return Err(PilError::InternalError(
                "Transform I AVX-512F received an unsupported method or filter".into(),
            ));
        }
    };
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.operation != OperationId::Transform
        || selection.implementation.mode != Mode::ImageI32
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard != guard
    {
        return Err(PilError::InternalError(
            "Transform I AVX-512F received an ineligible strategy selection".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn execute_pixels<const TRACK_VALIDITY: bool>(
    kernel: &Avx512FKernel,
    source: &RgbaImage,
    request: TransformRequest<'_>,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    let map = transform_map(request)?;
    let source_dimensions = CheckedDims::new(source.width(), source.height(), 4)?;
    let destination = CheckedDims::new(request.width, request.height, 4)?;
    if source.as_raw().len() != source_dimensions.total_bytes()
        || output.len() != destination.total_bytes()
        || (TRACK_VALIDITY && validity.len() != destination.total_pixels())
    {
        return Err(PilError::InternalError(
            "AVX-512F I Transform buffer shape mismatch".into(),
        ));
    }
    match request.filter {
        ResampleFilter::Nearest => transform_nearest_rows::<TRACK_VALIDITY>(
            kernel,
            source.as_raw(),
            source_dimensions,
            destination,
            map,
            fill_bytes(request),
            output,
            validity,
        )?,
        ResampleFilter::Bilinear => transform_rows::<TRACK_VALIDITY>(
            kernel,
            source.as_raw(),
            source_dimensions,
            destination,
            map,
            output,
            validity,
        )?,
        _ => {
            return Err(PilError::InternalError(
                "AVX-512F I Transform received an unsupported filter".into(),
            ));
        }
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn apply_mesh_record_with_kernel(
    kernel: &Avx512FKernel,
    source: &RgbaImage,
    request: TransformRequest<'_>,
    bbox: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    output: &mut [u8],
) -> Result<(), PilError> {
    let source_dimensions = CheckedDims::new(source.width(), source.height(), 4)?;
    let destination = CheckedDims::new(request.width, request.height, 4)?;
    if source.as_raw().len() != source_dimensions.total_bytes()
        || output.len() != destination.total_bytes()
        || request.data.len() != 12
    {
        return Err(PilError::InternalError(
            "AVX-512F I MESH buffer shape changed after admission".into(),
        ));
    }
    let clipped = mesh_request::clipped_box(bbox, destination.width, destination.height);
    if clipped.0 >= clipped.2 || clipped.1 >= clipped.3 {
        return Ok(());
    }
    match request.filter {
        ResampleFilter::Nearest => transform_mesh_nearest(
            kernel,
            source.as_raw(),
            source_dimensions,
            destination,
            clipped,
            coefficients,
            request.fill_is_none,
            output,
        ),
        ResampleFilter::Bilinear => transform_mesh_bilinear(
            kernel,
            source.as_raw(),
            source_dimensions,
            destination,
            clipped,
            coefficients,
            request.fill_is_none,
            output,
        ),
        _ => Err(PilError::InternalError(
            "AVX-512F I MESH received an unsupported filter".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_mesh_nearest(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_dimensions: CheckedDims,
    destination: CheckedDims,
    clipped: (usize, usize, usize, usize),
    coefficients: [f64; 8],
    fill_is_none: bool,
    output: &mut [u8],
) -> Result<(), PilError> {
    let (left, top, right, bottom) = clipped;
    let source_width = source_dimensions.width as usize;
    let source_height = source_dimensions.height as usize;
    let output_width = destination.width as usize;
    let mut blocks = 0_u64;
    for y in top..bottom {
        let mut x = left;
        while x < right {
            let count = (right - x).min(GATHER_LANES);
            let coordinates = mesh_nearest_coordinates(kernel, coefficients, clipped, x, y, count);
            let (indices, mask) =
                nearest_indices(&coordinates, count, source_width, source_height)?;
            // SAFETY: selection validation checks AVX-512F and nearest_indices
            // activates only complete dword samples inside the checked source.
            #[allow(unsafe_code)]
            let gathered = unsafe { avx512f_gather::gather_one(source, &indices, mask) };
            store_mesh_nearest(
                output,
                &gathered,
                mask,
                fill_is_none,
                output_width,
                x,
                y,
                count,
            );
            blocks = blocks.saturating_add(1);
            x += count;
        }
    }
    crate::compute::record_pipeline_operation_path("avx512f-i32-mesh-nearest-gather");
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn mesh_nearest_coordinates(
    kernel: &Avx512FKernel,
    coefficients: [f64; 8],
    clipped: (usize, usize, usize, usize),
    x: usize,
    y: usize,
    count: usize,
) -> [(i64, i64); GATHER_LANES] {
    let (left, top, _, _) = clipped;
    let mut coordinates = [(-1_i64, -1_i64); GATHER_LANES];
    for half in 0..2 {
        let offset = half * LANES;
        let active = count.saturating_sub(offset).min(LANES);
        if active == 0 {
            continue;
        }
        let x_centers = std::array::from_fn(|lane| (x + offset + lane - left) as f64 + 0.5);
        let local_y = (y - top) as f64 + 0.5;
        let (source_x, source_y) =
            kernel.projective_coordinates(coefficients, x_centers, local_y, true);
        for lane in 0..active {
            coordinates[offset + lane] = (
                nearest_sample_coordinate(source_x[lane]),
                nearest_sample_coordinate(source_y[lane]),
            );
        }
    }
    coordinates
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn store_mesh_nearest(
    output: &mut [u8],
    gathered: &[i32; GATHER_LANES],
    mask: u16,
    fill_is_none: bool,
    width: usize,
    x: usize,
    y: usize,
    count: usize,
) {
    for lane in 0..count {
        let pixel = y * width + x + lane;
        if mask & (1_u16 << lane) != 0 {
            output[pixel * 4..pixel * 4 + 4].copy_from_slice(&gathered[lane].to_le_bytes());
        } else if fill_is_none {
            output[pixel * 4..pixel * 4 + 4].fill(0);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_mesh_bilinear(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_dimensions: CheckedDims,
    destination: CheckedDims,
    clipped: (usize, usize, usize, usize),
    coefficients: [f64; 8],
    fill_is_none: bool,
    output: &mut [u8],
) -> Result<(), PilError> {
    let (left, top, right, bottom) = clipped;
    let source_width = source_dimensions.width as usize;
    let source_height = source_dimensions.height as usize;
    let output_width = destination.width as usize;
    let mut blocks = 0_u64;
    for y in top..bottom {
        let mut x = left;
        while x < right {
            let count = (right - x).min(GATHER_LANES);
            let samples = mesh_sample_block(
                kernel,
                coefficients,
                clipped,
                source_width,
                source_height,
                x,
                y,
                count,
            );
            let (indices, masks) = gather_indices(&samples, source_width)?;
            // SAFETY: selection validation checks AVX-512F; gather_indices
            // activates only complete dword samples in the checked source.
            #[allow(unsafe_code)]
            let gathered = unsafe { avx512f_gather::gather_four(source, &indices, masks) };
            store_mesh_bilinear(
                kernel,
                &samples,
                &gathered,
                fill_is_none,
                output,
                output_width,
                x,
                y,
                count,
            );
            blocks = blocks.saturating_add(1);
            x += count;
        }
    }
    crate::compute::record_pipeline_operation_path("avx512f-i32-mesh-bilinear-gather");
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn mesh_sample_block(
    kernel: &Avx512FKernel,
    coefficients: [f64; 8],
    clipped: (usize, usize, usize, usize),
    source_width: usize,
    source_height: usize,
    x: usize,
    y: usize,
    count: usize,
) -> [RotateSample; GATHER_LANES] {
    let (left, top, _, _) = clipped;
    let mut samples = [RotateSample::default(); GATHER_LANES];
    for half in 0..2 {
        let offset = half * LANES;
        let active = count.saturating_sub(offset).min(LANES);
        if active == 0 {
            continue;
        }
        let x_centers = std::array::from_fn(|lane| (x + offset + lane - left) as f64 + 0.5);
        let local_y = (y - top) as f64 + 0.5;
        let (source_x, source_y) =
            kernel.projective_coordinates(coefficients, x_centers, local_y, true);
        for lane in 0..active {
            samples[offset + lane] =
                sample_coordinates(source_x[lane], source_y[lane], source_width, source_height);
        }
    }
    samples
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn store_mesh_bilinear(
    kernel: &Avx512FKernel,
    samples: &[RotateSample; GATHER_LANES],
    gathered: &[[i32; GATHER_LANES]; 4],
    fill_is_none: bool,
    output: &mut [u8],
    width: usize,
    x: usize,
    y: usize,
    count: usize,
) {
    for half in 0..2 {
        let offset = half * LANES;
        let active = count.saturating_sub(offset).min(LANES);
        if active == 0 {
            continue;
        }
        let (neighbors, fx, fy) = interpolation_inputs(samples, gathered, offset);
        let values = kernel.interpolate_i32(neighbors, fx, fy);
        for lane in 0..active {
            let pixel = y * width + x + offset + lane;
            if samples[offset + lane].valid {
                output[pixel * 4..pixel * 4 + 4].copy_from_slice(&values[lane].to_le_bytes());
            } else if fill_is_none {
                output[pixel * 4..pixel * 4 + 4].fill(0);
            }
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_map(request: TransformRequest<'_>) -> Result<I32TransformMap, PilError> {
    match request.method {
        TransformMethod::Affine => {
            let [a, b, c, d, e, f] = request.data else {
                return Err(PilError::InternalError(
                    "AVX-512F I affine coefficients changed after admission".into(),
                ));
            };
            Ok(I32TransformMap::Affine([*a, *b, *c, *d, *e, *f]))
        }
        TransformMethod::Perspective => {
            let [a, b, c, d, e, f, g, h] = request.data else {
                return Err(PilError::InternalError(
                    "AVX-512F I perspective coefficients changed after admission".into(),
                ));
            };
            Ok(I32TransformMap::Perspective([
                *a, *b, *c, *d, *e, *f, *g, *h,
            ]))
        }
        TransformMethod::Quad => {
            let [a, b, c, d, e, f, g, h] = request.data else {
                return Err(PilError::InternalError(
                    "AVX-512F I quad coefficients changed after admission".into(),
                ));
            };
            Ok(I32TransformMap::Quad([*a, *b, *c, *d, *e, *f, *g, *h]))
        }
        TransformMethod::Mesh => Err(PilError::InternalError(
            "AVX-512F I Transform does not handle mesh records".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_rows<const TRACK_VALIDITY: bool>(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_dimensions: CheckedDims,
    destination: CheckedDims,
    map: I32TransformMap,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    let source_width = source_dimensions.width as usize;
    let source_height = source_dimensions.height as usize;
    let output_width = destination.width as usize;
    let mut vector_blocks = 0_u64;
    for y in 0..destination.height as usize {
        let mut x = 0;
        while x < output_width {
            let count = (output_width - x).min(GATHER_LANES);
            let samples = sample_block(kernel, map, source_width, source_height, x, y, count);
            let (indices, masks) = gather_indices(&samples, source_width)?;
            // SAFETY: validate_selection checks AVX-512F availability, while
            // CheckedDims and gather_indices guarantee complete dword samples.
            #[allow(unsafe_code)]
            let gathered = unsafe { avx512f_gather::gather_four(source, &indices, masks) };
            store_gather_halves::<TRACK_VALIDITY>(
                kernel,
                &samples,
                &gathered,
                output,
                validity,
                output_width,
                x,
                y,
                count,
            );
            vector_blocks = vector_blocks.saturating_add(1);
            x += count;
        }
    }
    let path = match map {
        I32TransformMap::Affine(_) => "avx512f-i32-gather",
        I32TransformMap::Perspective(_) | I32TransformMap::Quad(_) => {
            "avx512f-i32-projective-gather"
        }
    };
    crate::compute::record_pipeline_operation_path(path);
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_nearest_rows<const TRACK_VALIDITY: bool>(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_dimensions: CheckedDims,
    destination: CheckedDims,
    map: I32TransformMap,
    fill: [u8; 4],
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    let source_width = source_dimensions.width as usize;
    let source_height = source_dimensions.height as usize;
    let output_width = destination.width as usize;
    let fixed = match map {
        I32TransformMap::Affine(affine) => {
            crate::compute::pool_cpu::ops::transform::helpers::scalar::affine_nearest_fixed(
                affine,
                destination.width,
                destination.height,
            )
        }
        I32TransformMap::Perspective(_) | I32TransformMap::Quad(_) => None,
    };
    let mut vector_blocks = 0_u64;
    for y in 0..destination.height as usize {
        let mut x = 0;
        while x < output_width {
            let count = (output_width - x).min(GATHER_LANES);
            let coordinates = nearest_coordinates(kernel, map, fixed, x, y, count);
            let (indices, mask) =
                nearest_indices(&coordinates, count, source_width, source_height)?;
            // SAFETY: selection validation confirms AVX-512F, and nearest_indices
            // only activates lanes whose full dword lies within the checked source.
            #[allow(unsafe_code)]
            let gathered = unsafe { avx512f_gather::gather_one(source, &indices, mask) };
            store_nearest::<TRACK_VALIDITY>(
                output,
                validity,
                &gathered,
                mask,
                fill,
                output_width,
                x,
                y,
                count,
            );
            vector_blocks = vector_blocks.saturating_add(1);
            x += count;
        }
    }
    let path = match map {
        I32TransformMap::Affine(_) => "avx512f-i32-nearest-gather",
        I32TransformMap::Perspective(_) | I32TransformMap::Quad(_) => {
            "avx512f-i32-projective-nearest-gather"
        }
    };
    crate::compute::record_pipeline_operation_path(path);
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn nearest_coordinates(
    kernel: &Avx512FKernel,
    map: I32TransformMap,
    fixed: Option<[i64; 6]>,
    x: usize,
    y: usize,
    count: usize,
) -> [(i64, i64); GATHER_LANES] {
    let mut coordinates = [(-1_i64, -1_i64); GATHER_LANES];
    if let Some([step_x, step_y, origin_x, step_x_y, step_y_y, origin_y]) = fixed {
        for lane in 0..count {
            let column = (x + lane) as i64;
            let row = y as i64;
            coordinates[lane] = (
                (origin_x + row * step_y + column * step_x) >> 16,
                (origin_y + row * step_y_y + column * step_x_y) >> 16,
            );
        }
        return coordinates;
    }
    for half in 0..2 {
        let offset = half * LANES;
        let active = count.saturating_sub(offset).min(LANES);
        if active == 0 {
            continue;
        }
        let x_centers = std::array::from_fn(|lane| (x + offset + lane) as f64 + 0.5);
        let (source_x, source_y) = nearest_map_coordinates(kernel, map, x_centers, y as f64 + 0.5);
        for lane in 0..active {
            coordinates[offset + lane] = (
                nearest_sample_coordinate(source_x[lane]),
                nearest_sample_coordinate(source_y[lane]),
            );
        }
    }
    coordinates
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn nearest_sample_coordinate(value: f64) -> i64 {
    if !value.is_finite() || value < 0.0 {
        -1
    } else {
        value as i64
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn nearest_indices(
    coordinates: &[(i64, i64); GATHER_LANES],
    count: usize,
    width: usize,
    height: usize,
) -> Result<([i32; GATHER_LANES], u16), PilError> {
    let mut indices = [0_i32; GATHER_LANES];
    let mut mask = 0_u16;
    for (lane, &(x, y)) in coordinates.iter().take(count).enumerate() {
        if x < 0 || x >= width as i64 || y < 0 || y >= height as i64 {
            continue;
        }
        let index = i32::try_from(y as usize * width + x as usize).map_err(|_| {
            PilError::InternalError("AVX-512F I Transform nearest index overflow".into())
        })?;
        indices[lane] = index;
        mask |= 1_u16 << lane;
    }
    Ok((indices, mask))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn store_nearest<const TRACK_VALIDITY: bool>(
    output: &mut [u8],
    validity: &mut [u8],
    gathered: &[i32; GATHER_LANES],
    mask: u16,
    fill: [u8; 4],
    width: usize,
    x: usize,
    y: usize,
    count: usize,
) {
    for lane in 0..count {
        let pixel = y * width + x + lane;
        let valid = mask & (1_u16 << lane) != 0;
        if TRACK_VALIDITY {
            validity[pixel] = u8::from(valid);
        }
        if valid {
            let bytes = gathered[lane].to_le_bytes();
            output[pixel * 4..pixel * 4 + 4].copy_from_slice(&bytes);
        } else {
            output[pixel * 4..pixel * 4 + 4].copy_from_slice(&fill);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn sample_block(
    kernel: &Avx512FKernel,
    map: I32TransformMap,
    source_width: usize,
    source_height: usize,
    x: usize,
    y: usize,
    count: usize,
) -> [RotateSample; GATHER_LANES] {
    let mut samples = [RotateSample::default(); GATHER_LANES];
    for half in 0..2 {
        let offset = half * LANES;
        let active = count.saturating_sub(offset).min(LANES);
        if active == 0 {
            continue;
        }
        let x_centers = std::array::from_fn(|lane| (x + offset + lane) as f64 + 0.5);
        let (source_x, source_y) = map_coordinates(kernel, map, x_centers, y as f64 + 0.5);
        for lane in 0..active {
            samples[offset + lane] =
                sample_coordinates(source_x[lane], source_y[lane], source_width, source_height);
        }
    }
    samples
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn map_coordinates(
    kernel: &Avx512FKernel,
    map: I32TransformMap,
    x_centers: [f64; LANES],
    y_center: f64,
) -> ([f64; LANES], [f64; LANES]) {
    match map {
        I32TransformMap::Affine(affine) => {
            kernel.affine_coordinates_separate(affine, x_centers, y_center)
        }
        I32TransformMap::Perspective(data) => {
            kernel.projective_coordinates(data, x_centers, y_center, false)
        }
        I32TransformMap::Quad(data) => {
            kernel.projective_coordinates(data, x_centers, y_center, true)
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn nearest_map_coordinates(
    kernel: &Avx512FKernel,
    map: I32TransformMap,
    x_centers: [f64; LANES],
    y_center: f64,
) -> ([f64; LANES], [f64; LANES]) {
    match map {
        I32TransformMap::Affine(affine) => {
            // Generic affine nearest uses fused coordinates when Pillow's
            // fixed-point route is unavailable; filtered I32 uses separate
            // x86 multiply/add operations instead.
            kernel.affine_coordinates(affine, x_centers, y_center)
        }
        I32TransformMap::Perspective(data) => {
            kernel.projective_coordinates(data, x_centers, y_center, false)
        }
        I32TransformMap::Quad(data) => {
            kernel.projective_coordinates(data, x_centers, y_center, true)
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-exceptional-coordinates; parity=pending; benchmark=pending
fn sample_coordinates(x: f64, y: f64, width: usize, height: usize) -> RotateSample {
    if width == 0 || height == 0 {
        return RotateSample::default();
    }
    vector_interpolation::sample_coordinates_from_source(x, y, width, height)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn gather_indices(
    samples: &[RotateSample; GATHER_LANES],
    width: usize,
) -> Result<([[i32; GATHER_LANES]; 4], [u16; 4]), PilError> {
    let mut indices = [[0_i32; GATHER_LANES]; 4];
    let mut masks = [0_u16; 4];
    for (lane, sample) in samples.iter().enumerate() {
        if !sample.valid {
            continue;
        }
        let coordinates = [
            (sample.x0, sample.y0),
            (sample.x1, sample.y0),
            (sample.x0, sample.y1),
            (sample.x1, sample.y1),
        ];
        for (corner, (x, y)) in coordinates.into_iter().enumerate() {
            let index = i32::try_from(y * width + x).map_err(|_| {
                PilError::InternalError("AVX-512F I Transform gather index overflow".into())
            })?;
            indices[corner][lane] = index;
            masks[corner] |= 1_u16 << lane;
        }
    }
    Ok((indices, masks))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn store_gather_halves<const TRACK_VALIDITY: bool>(
    kernel: &Avx512FKernel,
    samples: &[RotateSample; GATHER_LANES],
    gathered: &[[i32; GATHER_LANES]; 4],
    output: &mut [u8],
    validity: &mut [u8],
    width: usize,
    x: usize,
    y: usize,
    count: usize,
) {
    for half in 0..2 {
        let offset = half * LANES;
        let active = count.saturating_sub(offset).min(LANES);
        if active == 0 {
            continue;
        }
        let (neighbors, fx, fy) = interpolation_inputs(samples, gathered, offset);
        let values = kernel.interpolate_i32(neighbors, fx, fy);
        for lane in 0..active {
            let pixel = y * width + x + offset + lane;
            let valid = samples[offset + lane].valid;
            if TRACK_VALIDITY {
                validity[pixel] = u8::from(valid);
            }
            if valid {
                let bytes = values[lane].to_le_bytes();
                output[pixel * 4..pixel * 4 + 4].copy_from_slice(&bytes);
            }
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn interpolation_inputs(
    samples: &[RotateSample; GATHER_LANES],
    gathered: &[[i32; GATHER_LANES]; 4],
    offset: usize,
) -> ([[i32; LANES]; 4], [f64; LANES], [f64; LANES]) {
    let mut neighbors = [[0_i32; LANES]; 4];
    let mut fx = [0.0; LANES];
    let mut fy = [0.0; LANES];
    for lane in 0..LANES {
        let sample = samples[offset + lane];
        fx[lane] = sample.fx;
        fy[lane] = sample.fy;
        for corner in 0..4 {
            neighbors[corner][lane] = gathered[corner][offset + lane];
        }
    }
    (neighbors, fx, fy)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn fill_bytes(request: TransformRequest<'_>) -> [u8; 4] {
    // ImageI32 stores one signed sample in these four bytes; an omitted fill
    // value is zero for every Transform method and filter.
    let (red, green, blue, alpha) = request.fill.unwrap_or((0, 0, 0, 0));
    [red, green, blue, alpha]
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn fill_output(output: &mut [u8], fill: [u8; 4]) {
    for pixel in output.chunks_exact_mut(4) {
        pixel.copy_from_slice(&fill);
    }
}
