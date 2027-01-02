//! Existing eight-lane perspective and quadrilateral nearest sampling.

use super::{affine::nearest_sample_coordinate_with_policy, vector_samples};
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;
use crate::error::PilError;
use wide::f64x8;

const LANES: usize = 8;

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute<const CHANNELS: usize, const SEPARATE: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    output_dimensions: (u32, u32),
    coefficients: &[f64],
    fill: [u8; 4],
    quad: bool,
) -> Result<Vec<u8>, PilError> {
    if !(1..=4).contains(&CHANNELS) {
        return Err(PilError::InternalError(
            "Transform vector kernel has an invalid native channel count".into(),
        ));
    }
    let source_len = checked_len::<CHANNELS>(source_dimensions.0, source_dimensions.1)?;
    let output_len = checked_len::<CHANNELS>(output_dimensions.0, output_dimensions.1)?;
    if source.len() != source_len || coefficients.len() != 8 {
        return Err(PilError::InternalError(
            "Transform vector projective input shape mismatch".into(),
        ));
    }
    if output_dimensions.0 == 0 || output_dimensions.1 == 0 {
        return try_filled_buffer(output_len, 0);
    }
    let mut output = try_filled_buffer(output_len, 0)?;
    execute_into::<CHANNELS, SEPARATE>(
        source,
        source_dimensions,
        output_dimensions,
        coefficients,
        fill,
        quad,
        &mut output,
    )?;
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into<const CHANNELS: usize, const SEPARATE: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    output_dimensions: (u32, u32),
    coefficients: &[f64],
    fill: [u8; 4],
    quad: bool,
    output: &mut [u8],
) -> Result<(), PilError> {
    execute_into_impl::<CHANNELS, false, SEPARATE>(
        source,
        source_dimensions,
        output_dimensions,
        coefficients,
        fill,
        quad,
        output,
        &mut [],
    )
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity<const CHANNELS: usize, const SEPARATE: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    output_dimensions: (u32, u32),
    coefficients: &[f64],
    fill: [u8; 4],
    quad: bool,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    execute_into_impl::<CHANNELS, true, SEPARATE>(
        source,
        source_dimensions,
        output_dimensions,
        coefficients,
        fill,
        quad,
        output,
        validity,
    )
}

// VERIFY: source=reviewed@2027-01-02/transform-nearest-policy; parity=pending; benchmark=pending
fn execute_into_impl<const CHANNELS: usize, const TRACK_VALIDITY: bool, const SEPARATE: bool>(
    source: &[u8],
    source_dimensions: (u32, u32),
    output_dimensions: (u32, u32),
    coefficients: &[f64],
    fill: [u8; 4],
    quad: bool,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    let (source_width, source_height) = source_dimensions;
    let (output_width, output_height) = output_dimensions;
    if !(1..=4).contains(&CHANNELS) {
        return Err(PilError::InternalError(
            "Transform vector kernel has an invalid native channel count".into(),
        ));
    }
    let source_len = checked_len::<CHANNELS>(source_width, source_height)?;
    let output_len = checked_len::<CHANNELS>(output_width, output_height)?;
    if output.len() != output_len {
        return Err(PilError::InternalError(
            "Transform vector projective destination buffer shape mismatch".into(),
        ));
    }
    if TRACK_VALIDITY && validity.len() != output_len / CHANNELS {
        return Err(PilError::InternalError(
            "Transform projective nearest validity buffer shape mismatch".into(),
        ));
    }
    if source.len() != source_len || coefficients.len() != 8 {
        return Err(PilError::InternalError(
            "Transform vector projective input shape mismatch".into(),
        ));
    }
    if output_width == 0 || output_height == 0 {
        return Ok(());
    }
    let coefficients: [f64; 8] = coefficients
        .try_into()
        .map_err(|_| PilError::InternalError("Transform coefficient count changed".into()))?;
    let mut blocks = 0u64;

    for y in 0..output_height as usize {
        for x in (0..output_width as usize).step_by(LANES) {
            let count = (output_width as usize - x).min(LANES);
            let (source_x, source_y) = source_points::<SEPARATE>(coefficients, quad, x, y, count);
            for lane in 0..count {
                let output_pixel = y * output_width as usize + x + lane;
                let output_start = output_pixel * CHANNELS;
                let input_x = nearest_sample_coordinate_with_policy::<SEPARATE>(source_x[lane]);
                let input_y = nearest_sample_coordinate_with_policy::<SEPARATE>(source_y[lane]);
                let valid = vector_samples::copy_nearest::<CHANNELS>(
                    source,
                    &mut output[output_start..output_start + CHANNELS],
                    source_dimensions,
                    (input_x, input_y),
                    fill,
                );
                if TRACK_VALIDITY {
                    validity[output_pixel] = u8::from(valid);
                }
            }
            blocks = blocks.saturating_add(1);
        }
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
fn checked_len<const CHANNELS: usize>(width: u32, height: u32) -> Result<usize, PilError> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(CHANNELS))
        .ok_or_else(|| PilError::ValueError("transform image is too large".into()))
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
fn source_points<const SEPARATE: bool>(
    coefficients: [f64; 8],
    quad: bool,
    destination_x: usize,
    destination_y: usize,
    count: usize,
) -> ([f64; LANES], [f64; LANES]) {
    let [a, b, c, d, e, f, g, h] = coefficients;
    let x = f64x8::new(std::array::from_fn(|lane| {
        if lane < count {
            (destination_x + lane) as f64
        } else {
            0.0
        }
    }));
    let y = f64x8::splat(destination_y as f64);
    if quad {
        let x = x + f64x8::splat(0.5);
        let y = y + f64x8::splat(0.5);
        let (source_x, source_y) = if SEPARATE {
            (
                f64x8::splat(a)
                    + f64x8::splat(b) * x
                    + f64x8::splat(c) * y
                    + f64x8::splat(d) * x * y,
                f64x8::splat(e)
                    + f64x8::splat(f) * x
                    + f64x8::splat(g) * y
                    + f64x8::splat(h) * x * y,
            )
        } else {
            use crate::compute::pool_cpu::ops::rotate::helpers::vector_interpolation::fused_mul_add;
            let sx = fused_mul_add(f64x8::splat(b), x, f64x8::splat(a));
            let sx = fused_mul_add(f64x8::splat(c), y, sx);
            let sy = fused_mul_add(f64x8::splat(f), x, f64x8::splat(e));
            let sy = fused_mul_add(f64x8::splat(g), y, sy);
            (
                fused_mul_add(f64x8::splat(d) * x, y, sx),
                fused_mul_add(f64x8::splat(h) * x, y, sy),
            )
        };
        (source_x.to_array(), source_y.to_array())
    } else {
        let x = x + f64x8::splat(0.5);
        let y = y + f64x8::splat(0.5);
        let (denominator, numerator_x, numerator_y) = if SEPARATE {
            (
                f64x8::splat(g) * x + f64x8::splat(h) * y,
                f64x8::splat(a) * x + f64x8::splat(b) * y,
                f64x8::splat(d) * x + f64x8::splat(e) * y,
            )
        } else {
            use crate::compute::pool_cpu::ops::rotate::helpers::vector_interpolation::fused_mul_add;
            (
                fused_mul_add(f64x8::splat(g), x, f64x8::splat(h) * y),
                fused_mul_add(f64x8::splat(a), x, f64x8::splat(b) * y),
                fused_mul_add(f64x8::splat(d), x, f64x8::splat(e) * y),
            )
        };
        let denominator = denominator + f64x8::splat(1.0);
        let source_x = (numerator_x + f64x8::splat(c)) / denominator;
        let source_y = (numerator_y + f64x8::splat(f)) / denominator;
        (source_x.to_array(), source_y.to_array())
    }
}
