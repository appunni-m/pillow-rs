//! Typed vector bilinear Rotate for the native `I` and `F` scalar carriers.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::ops::rotate::helpers::geometry::rotate_geometry;
use crate::compute::pool_cpu::ops::rotate::helpers::vector_interpolation::{self, LANES};
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::compute::registry::support::StrategySelection;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::registry::support::{OperationId, StrategyGuard};
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::{Mode, Rgba, RgbaImage};
use wide::{f32x8, f64x8, i32x8};

// VERIFY: source=reviewed@2027-01-02/rotate-vector-architecture; parity=pending; benchmark=pending
pub(crate) fn execute<const FLOAT: bool, const GEOMETRY_FUSED: bool>(
    image: &RgbaImage,
    request: RotateRequest,
) -> Result<RgbaImage, PilError> {
    let geometry = rotate_geometry(image.width(), image.height(), request);
    let dimensions = CheckedDims::new(geometry.width, geometry.height, 4)?;
    let width = usize::try_from(image.width())
        .map_err(|_| PilError::ValueError("Rotate source width overflow".into()))?;
    let height = usize::try_from(image.height())
        .map_err(|_| PilError::ValueError("Rotate source height overflow".into()))?;
    let source_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| PilError::ValueError("Rotate source dimensions overflow".into()))?;
    if width == 0
        || height == 0
        || geometry.width == 0
        || geometry.height == 0
        || image.as_raw().len() != source_len
    {
        return Err(PilError::InternalError(
            "Rotate typed bilinear source buffer shape mismatch".into(),
        ));
    }

    let fill = request.fill.unwrap_or((0, 0, 0, 0));
    let fill_bytes = [fill.0, fill.1, fill.2, fill.3];
    let scalar_fill = if FLOAT {
        f32::from_le_bytes(fill_bytes) as f64
    } else {
        i32::from_le_bytes(fill_bytes) as f64
    };
    let mut output = dimensions.try_alloc_buffer()?;
    let destination_width = geometry.width as usize;
    let destination_height = geometry.height as usize;
    let mut vector_blocks = 0_u64;
    for y in 0..destination_height {
        let mut x = 0_usize;
        while x < destination_width {
            let active = (destination_width - x).min(LANES);
            let samples = typed_samples::<FLOAT, GEOMETRY_FUSED>(
                image.as_raw(),
                width,
                height,
                geometry.affine,
                x,
                y,
                active,
                scalar_fill,
            );
            let values = bilinear_vector::<FLOAT>(&samples).to_array();
            for lane in 0..active {
                let bytes = if FLOAT {
                    (values[lane] as f32).to_le_bytes()
                } else {
                    (values[lane] as i32).to_le_bytes()
                };
                let index = (y * destination_width + x + lane) * 4;
                output[index..index + 4].copy_from_slice(&bytes);
            }
            vector_blocks = vector_blocks.saturating_add(1);
            x += active;
        }
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    crate::image_utils::typed_bytes_to_buffer::<Rgba<u8>>(dimensions, output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute_avx512f<const FLOAT: bool>(
    image: &RgbaImage,
    request: RotateRequest,
    selection: &StrategySelection,
    mode: Mode,
) -> Result<RgbaImage, PilError> {
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        let _ = (image, request, selection, mode, FLOAT);
        Err(PilError::InternalError(
            "Rotate typed AVX-512F strategy is unavailable on this target".into(),
        ))
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        validate_avx512f_selection::<FLOAT>(selection, mode)?;
        execute_avx512f_inner::<FLOAT>(image, request)
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_avx512f_selection<const FLOAT: bool>(
    selection: &StrategySelection,
    mode: Mode,
) -> Result<(), PilError> {
    let expected_mode = if FLOAT {
        Mode::ImageF32
    } else {
        Mode::ImageI32
    };
    let implementation = selection.implementation;
    if mode != expected_mode
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::Rotate
        || implementation.mode != expected_mode
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != (StrategyGuard::RotateTypedAvx512F { channels: 4 })
    {
        return Err(PilError::InternalError(
            "Rotate typed AVX-512F received an ineligible strategy selection".into(),
        ));
    }
    Ok(())
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn execute_avx512f_inner<const FLOAT: bool>(
    image: &RgbaImage,
    request: RotateRequest,
) -> Result<RgbaImage, PilError> {
    let geometry = rotate_geometry(image.width(), image.height(), request);
    let dimensions = CheckedDims::new(geometry.width, geometry.height, 4)?;
    let (width, height) = checked_source_dimensions(image)?;
    let scalar_fill = typed_fill::<FLOAT>(request);
    let mut output = dimensions.try_alloc_buffer()?;
    let destination_width = geometry.width as usize;
    let destination_height = geometry.height as usize;
    let mut vector_blocks = 0_u64;
    for y in 0..destination_height {
        let mut x = 0_usize;
        while x < destination_width {
            let active = (destination_width - x).min(AVX512_LANES);
            execute_avx512f_block::<FLOAT>(
                image.as_raw(),
                &mut output,
                width,
                height,
                geometry.affine,
                destination_width,
                x,
                y,
                active,
                scalar_fill,
            );
            vector_blocks = vector_blocks.saturating_add(1);
            x += active;
        }
    }
    crate::compute::record_pipeline_operation_path("avx512f-typed-gather");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    crate::image_utils::typed_bytes_to_buffer::<Rgba<u8>>(dimensions, output)
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
const AVX512_LANES: usize = 16;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn checked_source_dimensions(image: &RgbaImage) -> Result<(usize, usize), PilError> {
    let width = usize::try_from(image.width())
        .map_err(|_| PilError::ValueError("Rotate source width overflow".into()))?;
    let height = usize::try_from(image.height())
        .map_err(|_| PilError::ValueError("Rotate source height overflow".into()))?;
    let expected_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| PilError::ValueError("Rotate source dimensions overflow".into()))?;
    if width == 0 || height == 0 || image.as_raw().len() != expected_len {
        return Err(PilError::InternalError(
            "Rotate typed bilinear source buffer shape mismatch".into(),
        ));
    }
    Ok((width, height))
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn typed_fill<const FLOAT: bool>(request: RotateRequest) -> f64 {
    let fill = request.fill.unwrap_or((0, 0, 0, 0));
    let bytes = [fill.0, fill.1, fill.2, fill.3];
    if FLOAT {
        f64::from(f32::from_le_bytes(bytes))
    } else {
        f64::from(i32::from_le_bytes(bytes))
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2027-01-02/rotate-vector-architecture; parity=pending; benchmark=pending
fn execute_avx512f_block<const FLOAT: bool>(
    source: &[u8],
    output: &mut [u8],
    width: usize,
    height: usize,
    affine: [f64; 6],
    destination_width: usize,
    x: usize,
    y: usize,
    active: usize,
    scalar_fill: f64,
) {
    let samples = std::array::from_fn(|lane| {
        if lane < active {
            vector_interpolation::sample_coordinates_with::<false>(
                affine,
                width,
                height,
                x + lane,
                y,
            )
        } else {
            vector_interpolation::RotateSample::default()
        }
    });
    let (indices, masks) = gather_indices(&samples, width);
    // SAFETY: the selected strategy was validated for AVX-512F; masks contain
    // only valid in-bounds four-byte samples with signed-representable indices.
    #[allow(unsafe_code)]
    let gathered = unsafe {
        crate::compute::pool_cpu::helpers::sample::avx512f_gather::gather_four(
            source, &indices, masks,
        )
    };
    for half in 0..2 {
        let typed =
            gathered_samples::<FLOAT>(source, width, &samples, &gathered, half, scalar_fill);
        let values = bilinear_vector::<FLOAT>(&typed).to_array();
        write_output_half::<FLOAT>(output, &values, destination_width, x, y, half, active);
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn gather_indices(
    samples: &[vector_interpolation::RotateSample; AVX512_LANES],
    width: usize,
) -> ([[i32; AVX512_LANES]; 4], [u16; 4]) {
    let mut indices = [[0_i32; AVX512_LANES]; 4];
    let mut masks = [0_u16; 4];
    for (lane, sample) in samples.iter().enumerate() {
        if !sample.valid {
            continue;
        }
        for (neighbor, (x, y)) in sample_coordinates(*sample).into_iter().enumerate() {
            if let Ok(index) = i32::try_from(y * width + x) {
                indices[neighbor][lane] = index;
                masks[neighbor] |= 1_u16 << lane;
            }
        }
    }
    (indices, masks)
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn gathered_samples<const FLOAT: bool>(
    source: &[u8],
    width: usize,
    samples: &[vector_interpolation::RotateSample; AVX512_LANES],
    gathered: &[[i32; AVX512_LANES]; 4],
    half: usize,
    scalar_fill: f64,
) -> TypedSamples {
    let mut typed = TypedSamples {
        p00: [scalar_fill; LANES],
        p10: [scalar_fill; LANES],
        p01: [scalar_fill; LANES],
        p11: [scalar_fill; LANES],
        fx: [0.0; LANES],
        fy: [0.0; LANES],
    };
    for local_lane in 0..LANES {
        let lane = half * LANES + local_lane;
        let sample = samples[lane];
        if !sample.valid {
            continue;
        }
        typed.fx[local_lane] = sample.fx;
        typed.fy[local_lane] = sample.fy;
        typed.p00[local_lane] = gathered_value::<FLOAT>(source, width, sample, 0, lane, gathered);
        typed.p10[local_lane] = gathered_value::<FLOAT>(source, width, sample, 1, lane, gathered);
        typed.p01[local_lane] = gathered_value::<FLOAT>(source, width, sample, 2, lane, gathered);
        typed.p11[local_lane] = gathered_value::<FLOAT>(source, width, sample, 3, lane, gathered);
    }
    typed
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn gathered_value<const FLOAT: bool>(
    source: &[u8],
    width: usize,
    sample: vector_interpolation::RotateSample,
    neighbor: usize,
    lane: usize,
    gathered: &[[i32; AVX512_LANES]; 4],
) -> f64 {
    let (x, y) = sample_coordinates(sample)[neighbor];
    let pixel = y * width + x;
    if i32::try_from(pixel).is_err() {
        return scalar_sample::<FLOAT>(source, width, x, y);
    }
    let value = gathered[neighbor][lane];
    if FLOAT {
        f64::from(f32::from_bits(value as u32))
    } else {
        f64::from(value)
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn sample_coordinates(sample: vector_interpolation::RotateSample) -> [(usize, usize); 4] {
    [
        (sample.x0, sample.y0),
        (sample.x1, sample.y0),
        (sample.x0, sample.y1),
        (sample.x1, sample.y1),
    ]
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn write_output_half<const FLOAT: bool>(
    output: &mut [u8],
    values: &[f64; LANES],
    destination_width: usize,
    x: usize,
    y: usize,
    half: usize,
    active: usize,
) {
    let block_start = half * LANES;
    let count = active.saturating_sub(block_start).min(LANES);
    for (lane, value) in values.iter().take(count).enumerate() {
        let bytes = if FLOAT {
            (*value as f32).to_le_bytes()
        } else {
            (*value as i32).to_le_bytes()
        };
        let pixel = (y * destination_width + x + block_start + lane) * 4;
        output[pixel..pixel + 4].copy_from_slice(&bytes);
    }
}

struct TypedSamples {
    p00: [f64; LANES],
    p10: [f64; LANES],
    p01: [f64; LANES],
    p11: [f64; LANES],
    fx: [f64; LANES],
    fy: [f64; LANES],
}

// VERIFY: source=reviewed@2027-01-02/rotate-vector-architecture; parity=pending; benchmark=pending
fn typed_samples<const FLOAT: bool, const GEOMETRY_FUSED: bool>(
    source: &[u8],
    width: usize,
    height: usize,
    affine: [f64; 6],
    destination_x: usize,
    destination_y: usize,
    active: usize,
    scalar_fill: f64,
) -> TypedSamples {
    let mut samples = TypedSamples {
        p00: [scalar_fill; LANES],
        p10: [scalar_fill; LANES],
        p01: [scalar_fill; LANES],
        p11: [scalar_fill; LANES],
        fx: [0.0; LANES],
        fy: [0.0; LANES],
    };
    for lane in 0..active {
        let sample = vector_interpolation::sample_coordinates_with::<GEOMETRY_FUSED>(
            affine,
            width,
            height,
            destination_x + lane,
            destination_y,
        );
        if !sample.valid {
            continue;
        }
        samples.fx[lane] = sample.fx;
        samples.fy[lane] = sample.fy;
        samples.p00[lane] = scalar_sample::<FLOAT>(source, width, sample.x0, sample.y0);
        samples.p10[lane] = scalar_sample::<FLOAT>(source, width, sample.x1, sample.y0);
        samples.p01[lane] = scalar_sample::<FLOAT>(source, width, sample.x0, sample.y1);
        samples.p11[lane] = scalar_sample::<FLOAT>(source, width, sample.x1, sample.y1);
    }
    samples
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn scalar_sample<const FLOAT: bool>(source: &[u8], width: usize, x: usize, y: usize) -> f64 {
    let index = (y * width + x) * 4;
    let bytes = [
        source[index],
        source[index + 1],
        source[index + 2],
        source[index + 3],
    ];
    if FLOAT {
        f64::from(f32::from_le_bytes(bytes))
    } else {
        f64::from(i32::from_le_bytes(bytes))
    }
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn bilinear_vector<const FLOAT: bool>(samples: &TypedSamples) -> f64x8 {
    let difference = |right: [f64; LANES], left: [f64; LANES]| {
        if FLOAT {
            let delta = f32x8::new(right.map(|value| value as f32))
                - f32x8::new(left.map(|value| value as f32));
            f64x8::new(delta.to_array().map(f64::from))
        } else {
            let delta = i32x8::new(right.map(|value| value as i32))
                - i32x8::new(left.map(|value| value as i32));
            f64x8::new(delta.to_array().map(f64::from))
        }
    };
    let fx = f64x8::new(samples.fx);
    let fy = f64x8::new(samples.fy);
    let top_delta = difference(samples.p10, samples.p00);
    let bottom_delta = difference(samples.p11, samples.p01);
    if FLOAT {
        let top = vector_interpolation::fused_mul_add(top_delta, fx, f64x8::new(samples.p00));
        let bottom = vector_interpolation::fused_mul_add(bottom_delta, fx, f64x8::new(samples.p01));
        vector_interpolation::fused_mul_add(bottom - top, fy, top)
    } else {
        let top = top_delta * fx + f64x8::new(samples.p00);
        let bottom = bottom_delta * fx + f64x8::new(samples.p01);
        (bottom - top) * fy + top
    }
}
