use super::{Arithmetic, PilError, ResampleFilter, sample_transform_scalar32};
use crate::checked_dims::try_repeat_slice;
use crate::compute::pool_cpu::helpers::allocation::try_filled_buffer;

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::transform) fn transform_projective_scalar32<
    const IS_FLOAT: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_dimensions: (u32, u32),
    dst_w: u32,
    dst_h: u32,
    data: &[f64],
    filter: &ResampleFilter,
    fill: Option<(u8, u8, u8, u8)>,
    _fill_is_none: bool,
    quad: bool,
) -> Result<Vec<u8>, PilError> {
    let output_len = usize::try_from(dst_w)
        .ok()
        .and_then(|width| {
            usize::try_from(dst_h)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    let mut output = try_filled_buffer(output_len, 0)?;
    let fill_word = fill
        .map(|color| [color.0, color.1, color.2, color.3])
        .unwrap_or([0; 4]);
    for pixel in output.chunks_exact_mut(4) {
        pixel.copy_from_slice(&fill_word);
    }
    transform_projective_scalar32_into::<IS_FLOAT, A>(
        arithmetic,
        source,
        source_dimensions,
        dst_w,
        dst_h,
        data,
        filter,
        fill,
        _fill_is_none,
        quad,
        &mut output,
    )?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::transform) fn transform_projective_scalar32_into<
    const IS_FLOAT: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_dimensions: (u32, u32),
    dst_w: u32,
    dst_h: u32,
    data: &[f64],
    filter: &ResampleFilter,
    _fill: Option<(u8, u8, u8, u8)>,
    _fill_is_none: bool,
    quad: bool,
    output: &mut [u8],
) -> Result<(), PilError> {
    transform_projective_scalar32_into_impl::<IS_FLOAT, false, A>(
        arithmetic,
        source,
        source_dimensions,
        dst_w,
        dst_h,
        data,
        filter,
        _fill,
        _fill_is_none,
        quad,
        output,
        &mut [],
    )
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::transform) fn transform_projective_scalar32_into_with_validity<
    const IS_FLOAT: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_dimensions: (u32, u32),
    dst_w: u32,
    dst_h: u32,
    data: &[f64],
    filter: &ResampleFilter,
    fill: Option<(u8, u8, u8, u8)>,
    fill_is_none: bool,
    quad: bool,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    transform_projective_scalar32_into_impl::<IS_FLOAT, true, A>(
        arithmetic,
        source,
        source_dimensions,
        dst_w,
        dst_h,
        data,
        filter,
        fill,
        fill_is_none,
        quad,
        output,
        validity,
    )
}

// VERIFY: source=reviewed@2027-01-02/transform-exceptional-coordinates; parity=pending; benchmark=pending
fn transform_projective_scalar32_into_impl<
    const IS_FLOAT: bool,
    const TRACK_VALIDITY: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_dimensions: (u32, u32),
    dst_w: u32,
    dst_h: u32,
    data: &[f64],
    filter: &ResampleFilter,
    _fill: Option<(u8, u8, u8, u8)>,
    _fill_is_none: bool,
    quad: bool,
    output: &mut [u8],
    validity: &mut [u8],
) -> Result<(), PilError> {
    let (src_w, src_h) = source_dimensions;
    let source_len = usize::try_from(src_w)
        .ok()
        .and_then(|width| {
            usize::try_from(src_h)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    let output_pixels = usize::try_from(dst_w)
        .ok()
        .and_then(|width| {
            usize::try_from(dst_h)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    if source.len() / 4 != source_len {
        return Err(PilError::InternalError(
            "Scalar32 projective source buffer shape mismatch".into(),
        ));
    }
    let output_len = output_pixels
        .checked_mul(4)
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    if output.len() != output_len {
        return Err(PilError::InternalError(
            "Scalar32 projective destination buffer shape mismatch".into(),
        ));
    }
    if TRACK_VALIDITY && validity.len() != output_pixels {
        return Err(PilError::InternalError(
            "Scalar32 projective validity buffer shape mismatch".into(),
        ));
    }
    let source_at = |dx: f64, dy: f64| -> Option<(f64, f64)> {
        let xin = dx + 0.5;
        let yin = dy + 0.5;
        let (sx, sy) = if quad {
            let sx_linear = arithmetic.geometry_madd(data[1], xin, data[0]);
            let sx_linear = arithmetic.geometry_madd(data[2], yin, sx_linear);
            let sx = arithmetic.geometry_madd(data[3] * xin, yin, sx_linear);
            let sy_linear = arithmetic.geometry_madd(data[5], xin, data[4]);
            let sy_linear = arithmetic.geometry_madd(data[6], yin, sy_linear);
            let sy = arithmetic.geometry_madd(data[7] * xin, yin, sy_linear);
            (sx, sy)
        } else {
            let denominator = arithmetic.geometry_madd(data[6], xin, data[7] * yin) + 1.0;
            let sx =
                (arithmetic.geometry_madd(data[0], xin, data[1] * yin) + data[2]) / denominator;
            let sy =
                (arithmetic.geometry_madd(data[3], xin, data[4] * yin) + data[5]) / denominator;
            (sx, sy)
        };
        Some((sx, sy))
    };

    for dy in 0..dst_h {
        for dx in 0..dst_w {
            let output_index = (dy as usize) * dst_w as usize + dx as usize;
            let coordinate = source_at(f64::from(dx), f64::from(dy)).filter(|(sx, sy)| {
                if matches!(filter, ResampleFilter::Nearest) {
                    let x = arithmetic.nearest_coordinate(*sx);
                    let y = arithmetic.nearest_coordinate(*sy);
                    x >= 0 && x < i64::from(src_w) && y >= 0 && y < i64::from(src_h)
                } else {
                    src_w > 0
                        && src_h > 0
                        && !(*sx < 0.0
                            || *sx >= f64::from(src_w)
                            || *sy < 0.0
                            || *sy >= f64::from(src_h))
                }
            });
            if TRACK_VALIDITY {
                validity[output_index] = u8::from(coordinate.is_some());
            }
            if let Some((sx, sy)) = coordinate {
                let start = output_index * 4;
                output[start..start + 4].copy_from_slice(
                    &sample_transform_scalar32::<IS_FLOAT, A>(
                        &arithmetic,
                        source,
                        src_w,
                        src_h,
                        sx,
                        sy,
                        filter,
                    ),
                );
            }
        }
    }

    Ok(())
}

/// Apply Pillow's typed 32-bit filters to a piecewise quadrilateral mesh.
#[inline]
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::transform) fn transform_mesh_scalar32_record<
    const IS_FLOAT: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_width: u32,
    source_height: u32,
    source_width_f64: f64,
    source_height_f64: f64,
    destination_width: u32,
    destination_height: u32,
    mesh: &[f64],
    output: &mut [u8],
    fill_is_none: bool,
    filter: &ResampleFilter,
) {
    let x0_d = mesh[0] as i64;
    let y0_d = mesh[1] as i64;
    let x1_d = mesh[2] as i64;
    let y1_d = mesh[3] as i64;
    let width = x1_d.saturating_sub(x0_d);
    let height = y1_d.saturating_sub(y0_d);
    if width <= 0 || height <= 0 {
        return;
    }
    let inverse_width = 1.0 / width as f64;
    let inverse_height = 1.0 / height as f64;
    let x0_s = mesh[4];
    let y0_s = mesh[5];
    let x1_s = mesh[6];
    let y1_s = mesh[7];
    let x2_s = mesh[8];
    let y2_s = mesh[9];
    let x3_s = mesh[10];
    let y3_s = mesh[11];
    let coefficients = [
        x0_s,
        (x3_s - x0_s) * inverse_width,
        (x1_s - x0_s) * inverse_height,
        (x2_s - x1_s - x3_s + x0_s) * inverse_width * inverse_height,
        y0_s,
        (y3_s - y0_s) * inverse_width,
        (y1_s - y0_s) * inverse_height,
        (y2_s - y1_s - y3_s + y0_s) * inverse_width * inverse_height,
    ];
    apply_mesh_scalar32_record_with_coefficients::<IS_FLOAT, A>(
        arithmetic,
        source,
        source_width,
        source_height,
        source_width_f64,
        source_height_f64,
        destination_width,
        destination_height,
        (x0_d, y0_d, x1_d, y1_d),
        coefficients,
        output,
        fill_is_none,
        filter,
    );
}

// VERIFY: source=reviewed@2027-01-02/transform-exceptional-coordinates; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::transform) fn transform_mesh_scalar32_record_with_coefficients<
    const IS_FLOAT: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_width: u32,
    source_height: u32,
    source_width_f64: f64,
    source_height_f64: f64,
    destination_width: u32,
    destination_height: u32,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    output: &mut [u8],
    fill_is_none: bool,
    filter: &ResampleFilter,
) {
    apply_mesh_scalar32_record_with_coefficients::<IS_FLOAT, A>(
        arithmetic,
        source,
        source_width,
        source_height,
        source_width_f64,
        source_height_f64,
        destination_width,
        destination_height,
        box_coordinates,
        coefficients,
        output,
        fill_is_none,
        filter,
    );
}

// VERIFY: source=reviewed@2027-01-02/transform-exceptional-coordinates; parity=pending; benchmark=pending
#[inline]
fn apply_mesh_scalar32_record_with_coefficients<const IS_FLOAT: bool, A: Arithmetic>(
    arithmetic: A,
    source: &[u8],
    source_width: u32,
    source_height: u32,
    source_width_f64: f64,
    source_height_f64: f64,
    destination_width: u32,
    destination_height: u32,
    (x0_d, y0_d, x1_d, y1_d): (i64, i64, i64, i64),
    coefficients: [f64; 8],
    output: &mut [u8],
    fill_is_none: bool,
    filter: &ResampleFilter,
) {
    let x0 = x0_d.max(0).min(i64::from(destination_width));
    let y0 = y0_d.max(0).min(i64::from(destination_height));
    let x1 = x1_d.max(0).min(i64::from(destination_width));
    let y1 = y1_d.max(0).min(i64::from(destination_height));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for destination_y in y0..y1 {
        let local_y = (destination_y - y0) as f64 + 0.5;
        for destination_x in x0..x1 {
            let local_x = (destination_x - x0) as f64 + 0.5;
            let sx_linear = arithmetic.geometry_madd(
                coefficients[2],
                local_y,
                arithmetic.geometry_madd(coefficients[1], local_x, coefficients[0]),
            );
            let sx = arithmetic.geometry_madd(coefficients[3] * local_x, local_y, sx_linear);
            let sy_linear = arithmetic.geometry_madd(
                coefficients[6],
                local_y,
                arithmetic.geometry_madd(coefficients[5], local_x, coefficients[4]),
            );
            let sy = arithmetic.geometry_madd(coefficients[7] * local_x, local_y, sy_linear);
            let output_index =
                destination_y as usize * destination_width as usize + destination_x as usize;
            let outside = if matches!(filter, ResampleFilter::Nearest) {
                let x = arithmetic.nearest_coordinate(sx);
                let y = arithmetic.nearest_coordinate(sy);
                x < 0 || x >= i64::from(source_width) || y < 0 || y >= i64::from(source_height)
            } else {
                source_width == 0
                    || source_height == 0
                    || sx < 0.0
                    || sx >= source_width_f64
                    || sy < 0.0
                    || sy >= source_height_f64
            };
            if outside {
                // ImagingGenericTransform clears a failed sample when
                // fillcolor is omitted; with an explicit fill the output was
                // initialized to that word and must retain a prior sample.
                if fill_is_none {
                    output[output_index * 4..output_index * 4 + 4].fill(0);
                }
                continue;
            }
            output[output_index * 4..output_index * 4 + 4].copy_from_slice(
                &sample_transform_scalar32::<IS_FLOAT, A>(
                    &arithmetic,
                    source,
                    source_width,
                    source_height,
                    sx,
                    sy,
                    filter,
                ),
            );
        }
    }
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::transform) fn transform_mesh_scalar32<
    const IS_FLOAT: bool,
    A: Arithmetic,
>(
    arithmetic: A,
    source: &[u8],
    source_dimensions: (u32, u32),
    dst_w: u32,
    dst_h: u32,
    mesh_data: &[f64],
    fill: Option<(u8, u8, u8, u8)>,
    fill_is_none: bool,
    filter: &ResampleFilter,
) -> Result<Vec<u8>, PilError> {
    let (src_w, src_h) = source_dimensions;
    let source_len = usize::try_from(src_w)
        .ok()
        .and_then(|width| {
            usize::try_from(src_h)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    let output_len = usize::try_from(dst_w)
        .ok()
        .and_then(|width| {
            usize::try_from(dst_h)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    if source.len() / 4 != source_len {
        return Err(PilError::InternalError(
            "Scalar32 mesh source buffer shape mismatch".into(),
        ));
    }
    let fill_word = fill
        .map(|color| [color.0, color.1, color.2, color.3])
        .unwrap_or([0; 4]);
    let _ = output_len
        .checked_mul(4)
        .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
    let mut output = try_repeat_slice(&fill_word, output_len)?;
    let sw_f = f64::from(src_w);
    let sh_f = f64::from(src_h);

    for mesh in mesh_data.chunks_exact(12) {
        transform_mesh_scalar32_record::<IS_FLOAT, A>(
            arithmetic,
            source,
            src_w,
            src_h,
            sw_f,
            sh_f,
            dst_w,
            dst_h,
            mesh,
            &mut output,
            fill_is_none,
            filter,
        );
    }

    Ok(output)
}
