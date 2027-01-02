//! AVX-512F F32 affine/projective bilinear and mesh Transform strategies.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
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
use crate::raster::{DynamicImage, RgbaImage};

const GATHER_LANES: usize = 16;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbaImage,
    request: TransformRequest<'_>,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    validate_selection(selection, request)?;
    let destination = CheckedDims::new(request.width, request.height, 4)?;
    let fill = fill_bytes(request.fill);
    let mut output = try_filled_buffer(destination.total_bytes(), 0)?;
    if fill != [0; 4] {
        for pixel in output.chunks_exact_mut(4) {
            pixel.copy_from_slice(&fill);
        }
    }
    let kernel = checked_kernel(selection)?;
    if matches!(request.method, TransformMethod::Mesh) {
        let (bbox, coefficients) = mesh_request::record_parameters(request)?;
        apply_mesh_record_with_kernel(&kernel, source, request, bbox, coefficients, &mut output)?;
    } else {
        execute_pixels::<false>(&kernel, source, request, &mut output, &mut [])?;
    }
    let image = RgbaImage::from_raw(request.width, request.height, output).ok_or_else(|| {
        PilError::InternalError("Transform F output buffer shape mismatch".into())
    })?;
    Ok(DynamicImage::ImageF32(image))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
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

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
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

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    source: &RgbaImage,
    output: &mut RgbaImage,
    request: TransformRequest<'_>,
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
            "Transform F MESH record changed after strategy selection".into(),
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
    let guard = match request.method {
        TransformMethod::Affine => StrategyGuard::TransformF32AffineBilinear {
            minimum_output_width: LANES as u32,
        },
        TransformMethod::Perspective | TransformMethod::Quad => {
            StrategyGuard::TransformF32ProjectiveBilinear {
                minimum_output_width: LANES as u32,
            }
        }
        TransformMethod::Mesh => match request.filter {
            ResampleFilter::Nearest => StrategyGuard::TransformF32MeshNearest {
                minimum_record_width: GATHER_LANES as u32,
            },
            ResampleFilter::Bilinear => StrategyGuard::TransformF32MeshBilinear {
                minimum_record_width: LANES as u32,
            },
            _ => {
                return Err(PilError::InternalError(
                    "Transform F AVX-512F MESH requires nearest or bilinear sampling".into(),
                ));
            }
        },
    };
    if selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.operation != OperationId::Transform
        || selection.implementation.mode != crate::raster::Mode::ImageF32
        || selection.implementation.architecture != Architecture::Avx512F
        || selection.guard != guard
    {
        return Err(PilError::InternalError(
            "Transform F AVX-512F received an ineligible strategy selection".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn execute_pixels<const TRACK_VALIDITY: bool>(
    kernel: &Avx512FKernel,
    source: &RgbaImage,
    request: TransformRequest<'_>,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    if !matches!(request.filter, ResampleFilter::Bilinear) {
        return Err(PilError::InternalError(
            "AVX-512F F Transform requires bilinear sampling".into(),
        ));
    }
    let expected_data_len = match request.method {
        TransformMethod::Affine => 6,
        TransformMethod::Perspective | TransformMethod::Quad => 8,
        TransformMethod::Mesh => {
            return Err(PilError::InternalError(
                "AVX-512F F Transform does not handle mesh records".into(),
            ));
        }
    };
    if request.data.len() != expected_data_len {
        return Err(PilError::InternalError(
            "AVX-512F F Transform coefficient count changed after admission".into(),
        ));
    }
    let source_layout = CheckedDims::new(source.width(), source.height(), 4)?;
    let destination = CheckedDims::new(request.width, request.height, 4)?;
    if source.as_raw().len() != source_layout.total_bytes()
        || output.len() != destination.total_bytes()
        || (TRACK_VALIDITY && validity.len() != destination.total_pixels())
    {
        return Err(PilError::InternalError(
            "AVX-512F F Transform buffer shape mismatch".into(),
        ));
    }
    transform_rows::<TRACK_VALIDITY>(
        kernel,
        source.as_raw(),
        source_layout,
        destination,
        request.method.clone(),
        request.data,
        output,
        validity,
    )?;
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
    if !matches!(request.method, TransformMethod::Mesh) || request.data.len() != 12 {
        return Err(PilError::InternalError(
            "AVX-512F F MESH requires one record".into(),
        ));
    }
    let source_layout = CheckedDims::new(source.width(), source.height(), 4)?;
    let destination = CheckedDims::new(request.width, request.height, 4)?;
    if source.as_raw().len() != source_layout.total_bytes()
        || output.len() != destination.total_bytes()
    {
        return Err(PilError::InternalError(
            "AVX-512F F MESH buffer shape changed after admission".into(),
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
            source_layout,
            destination,
            clipped,
            coefficients,
            request.fill_is_none,
            output,
        ),
        ResampleFilter::Bilinear => {
            transform_mesh_bilinear(
                kernel,
                source.as_raw(),
                source_layout,
                destination,
                clipped,
                coefficients,
                request.fill_is_none,
                output,
            );
            Ok(())
        }
        _ => Err(PilError::InternalError(
            "AVX-512F F MESH received an unsupported filter".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_mesh_nearest(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_layout: CheckedDims,
    destination: CheckedDims,
    clipped: (usize, usize, usize, usize),
    coefficients: [f64; 8],
    fill_is_none: bool,
    output: &mut [u8],
) -> Result<(), PilError> {
    let (left, top, right, bottom) = clipped;
    let source_width = source_layout.width as usize;
    let source_height = source_layout.height as usize;
    let output_width = destination.width as usize;
    let mut blocks = 0_u64;
    for y in top..bottom {
        let mut x = left;
        while x < right {
            let count = (right - x).min(GATHER_LANES);
            let coordinates = mesh_nearest_coordinates(kernel, coefficients, clipped, x, y, count);
            let (indices, mask) =
                nearest_indices(&coordinates, count, source_width, source_height)?;
            // SAFETY: strategy admission checks AVX-512F and the mode guard
            // bounds every active gather index to the checked source buffer.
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
    crate::compute::record_pipeline_operation_path("avx512f-f32-mesh-nearest-gather");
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
                nearest_coordinate(source_x[lane]),
                nearest_coordinate(source_y[lane]),
            );
        }
    }
    coordinates
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn nearest_coordinate(value: f64) -> i64 {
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
            PilError::InternalError("AVX-512F F MESH nearest index overflow".into())
        })?;
        indices[lane] = index;
        mask |= 1_u16 << lane;
    }
    Ok((indices, mask))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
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
        let start = (y * width + x + lane) * 4;
        if mask & (1_u16 << lane) != 0 {
            output[start..start + 4].copy_from_slice(&gathered[lane].to_le_bytes());
        } else if fill_is_none {
            output[start..start + 4].fill(0);
        }
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn transform_mesh_bilinear(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_layout: CheckedDims,
    destination: CheckedDims,
    clipped: (usize, usize, usize, usize),
    coefficients: [f64; 8],
    fill_is_none: bool,
    output: &mut [u8],
) {
    let (left, top, right, bottom) = clipped;
    let source_width = source_layout.width as usize;
    let source_height = source_layout.height as usize;
    let output_width = destination.width as usize;
    let mut blocks = 0_u64;
    for y in top..bottom {
        let mut x = left;
        while x < right {
            let count = (right - x).min(LANES);
            let x_centers = std::array::from_fn(|lane| (x + lane - left) as f64 + 0.5);
            let local_y = (y - top) as f64 + 0.5;
            let (source_x, source_y) =
                kernel.projective_coordinates(coefficients, x_centers, local_y, true);
            let (neighbors, fx, fy, valid) = gather_block(
                source,
                source_width,
                source_height,
                source_x,
                source_y,
                count,
            );
            let samples = kernel.interpolate_f32_separate(neighbors, fx, fy);
            store_mesh_block(
                output,
                output_width,
                x,
                y,
                count,
                samples,
                valid,
                fill_is_none,
            );
            blocks = blocks.saturating_add(1);
            x += count;
        }
    }
    crate::compute::record_pipeline_operation_path("avx512f-f32-mesh-bilinear");
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn store_mesh_block(
    output: &mut [u8],
    width: usize,
    x: usize,
    y: usize,
    count: usize,
    samples: [f32; LANES],
    valid: [bool; LANES],
    fill_is_none: bool,
) {
    for lane in 0..count {
        let start = (y * width + x + lane) * 4;
        if valid[lane] {
            output[start..start + 4].copy_from_slice(&samples[lane].to_le_bytes());
        } else if fill_is_none {
            output[start..start + 4].fill(0);
        }
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn transform_rows<const TRACK_VALIDITY: bool>(
    kernel: &Avx512FKernel,
    source: &[u8],
    source_layout: CheckedDims,
    destination: CheckedDims,
    method: TransformMethod,
    data: &[f64],
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    let source_width = source_layout.width as usize;
    let source_height = source_layout.height as usize;
    let destination_width = destination.width as usize;
    let destination_height = destination.height as usize;
    let mut vector_blocks = 0_u64;
    for y in 0..destination_height {
        let mut x = 0;
        while x < destination_width {
            let count = (destination_width - x).min(LANES);
            let x_centers = std::array::from_fn(|lane| (x + lane) as f64 + 0.5);
            let (source_x, source_y) =
                map_coordinates(kernel, &method, data, x_centers, y as f64 + 0.5)?;
            let (neighbors, fx, fy, valid) = gather_block(
                source,
                source_width,
                source_height,
                source_x,
                source_y,
                count,
            );
            let samples = if matches!(method, TransformMethod::Affine) {
                kernel.interpolate_f32(neighbors, fx, fy)
            } else {
                kernel.interpolate_f32_separate(neighbors, fx, fy)
            };
            store_block::<TRACK_VALIDITY>(
                output,
                validity,
                destination_width,
                y,
                x,
                count,
                samples,
                valid,
            );
            vector_blocks = vector_blocks.saturating_add(1);
            x += count;
        }
    }
    let path = if matches!(method, TransformMethod::Affine) {
        "avx512f-f32-affine-bilinear"
    } else {
        "avx512f-f32-projective-bilinear"
    };
    crate::compute::record_pipeline_operation_path(path);
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn map_coordinates(
    kernel: &Avx512FKernel,
    method: &TransformMethod,
    data: &[f64],
    x_centers: [f64; LANES],
    y_center: f64,
) -> Result<([f64; LANES], [f64; LANES]), PilError> {
    match method {
        TransformMethod::Affine => {
            let [a, b, c, d, e, f] = data else {
                return Err(PilError::InternalError(
                    "AVX-512F F affine coefficients changed after admission".into(),
                ));
            };
            Ok(kernel.affine_coordinates([*a, *b, *c, *d, *e, *f], x_centers, y_center))
        }
        TransformMethod::Perspective | TransformMethod::Quad => {
            let [a, b, c, d, e, f, g, h] = data else {
                return Err(PilError::InternalError(
                    "AVX-512F F projective coefficients changed after admission".into(),
                ));
            };
            Ok(kernel.projective_coordinates(
                [*a, *b, *c, *d, *e, *f, *g, *h],
                x_centers,
                y_center,
                matches!(method, TransformMethod::Quad),
            ))
        }
        TransformMethod::Mesh => Err(PilError::InternalError(
            "AVX-512F F Transform does not handle mesh records".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn gather_block(
    source: &[u8],
    source_width: usize,
    source_height: usize,
    source_x: [f64; LANES],
    source_y: [f64; LANES],
    count: usize,
) -> ([[f32; LANES]; 4], [f64; LANES], [f64; LANES], [bool; LANES]) {
    let mut neighbors = [[0.0; LANES]; 4];
    let mut fx = [0.0; LANES];
    let mut fy = [0.0; LANES];
    let mut valid = [false; LANES];
    for lane in 0..count {
        let Some(sample) =
            sample_coordinates(source_x[lane], source_y[lane], source_width, source_height)
        else {
            continue;
        };
        valid[lane] = true;
        fx[lane] = sample.fx;
        fy[lane] = sample.fy;
        let coordinates = [
            (sample.x0, sample.y0),
            (sample.x1, sample.y0),
            (sample.x0, sample.y1),
            (sample.x1, sample.y1),
        ];
        for (neighbor, (x, y)) in coordinates.into_iter().enumerate() {
            neighbors[neighbor][lane] = source_sample(source, source_width, x, y);
        }
    }
    (neighbors, fx, fy, valid)
}

// VERIFY: source=reviewed@2027-01-02/transform-exceptional-coordinates; parity=pending; benchmark=pending
fn sample_coordinates(
    source_x: f64,
    source_y: f64,
    width: usize,
    height: usize,
) -> Option<RotateSample> {
    if width == 0 || height == 0 {
        return None;
    }
    let sample =
        vector_interpolation::sample_coordinates_from_source(source_x, source_y, width, height);
    sample.valid.then_some(sample)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn source_sample(source: &[u8], width: usize, x: usize, y: usize) -> f32 {
    let start = (y * width + x) * 4;
    f32::from_le_bytes([
        source[start],
        source[start + 1],
        source[start + 2],
        source[start + 3],
    ])
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn store_block<const TRACK_VALIDITY: bool>(
    output: &mut [u8],
    validity: &mut [u8],
    width: usize,
    y: usize,
    x: usize,
    count: usize,
    samples: [f32; LANES],
    valid: [bool; LANES],
) {
    for lane in 0..count {
        let pixel = y * width + x + lane;
        if TRACK_VALIDITY {
            validity[pixel] = u8::from(valid[lane]);
        }
        if valid[lane] {
            let start = pixel * 4;
            output[start..start + 4].copy_from_slice(&samples[lane].to_le_bytes());
        }
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn fill_bytes(fill: Option<(u8, u8, u8, u8)>) -> [u8; 4] {
    let (r, g, b, a) = fill.unwrap_or((0, 0, 0, 0));
    [r, g, b, a]
}
