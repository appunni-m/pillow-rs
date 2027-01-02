//! Scalar I/F affine interpolation path.

use crate::compute::pool_cpu::ops::rotate::helpers::geometry::{
    discrete_angle, identity_contract, rotate_geometry,
};
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::pipeline::ResampleFilter;
use crate::raster::{Rgba, RgbaImage};

use super::cubic::{
    horizontal_f32 as rotate_cubic_horizontal_f32, horizontal_i32 as rotate_cubic_horizontal_i32,
    vertical_f64 as rotate_cubic_vertical_f64, vertical_f64_fma as rotate_cubic_vertical_f64_fma,
};
// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending

/// Apply Pillow's bilinear/bicubic transform to native four-byte `I`/`F`
/// samples.
///
/// These modes are represented by four bytes in the backend image, but the
/// transform kernel operates on one signed 32-bit or float32 sample. Pillow's
/// scalar affine kernels accumulate the bilinear value in double precision;
/// `F` then stores float32 and `I` truncates the result toward zero.
fn rotate_arbitrary_scalar<const FLOAT: bool, const FUSED: bool>(
    source: &[u8],
    source_size: (u32, u32),
    destination_size: (u32, u32),
    channels: usize,
    affine: [f64; 6],
    fill: (u8, u8, u8, u8),
    filter: ResampleFilter,
    output: &mut [u8],
) {
    let [a, b, c, d, e, f] = affine;
    let (source_width, source_height) = source_size;
    let (destination_width, destination_height) = destination_size;
    let scalar_fill = if FLOAT {
        f32::from_le_bytes([fill.0, fill.1, fill.2, fill.3]) as f64
    } else {
        i32::from_le_bytes([fill.0, fill.1, fill.2, fill.3]) as f64
    };

    if source_width == 0 || source_height == 0 {
        for output_index in (0..destination_width as usize * destination_height as usize)
            .map(|index| index * channels)
        {
            let bytes = if FLOAT {
                (scalar_fill as f32).to_le_bytes()
            } else {
                (scalar_fill as i32).to_le_bytes()
            };
            output[output_index..output_index + 4].copy_from_slice(&bytes);
        }
        return;
    }

    for dy in 0..destination_height {
        for dx in 0..destination_width {
            let xin = dx as f64 + 0.5;
            let yin = dy as f64 + 0.5;
            // The selected baseline controls affine contraction. The filter
            // subtracts 0.5 after the center-space bounds check.
            let sx = super::geometry::affine_coordinate_with::<FUSED>(a, xin, b, yin, c);
            let sy = super::geometry::affine_coordinate_with::<FUSED>(d, xin, e, yin, f);
            let output_index = (dy as usize * destination_width as usize + dx as usize) * channels;

            let value = rotate_scalar_sample::<FLOAT>(
                source,
                source_width,
                source_height,
                channels,
                sx,
                sy,
                filter,
                scalar_fill,
            );

            let bytes = if FLOAT {
                (value as f32).to_le_bytes()
            } else {
                (value as i32).to_le_bytes()
            };
            output[output_index..output_index + 4].copy_from_slice(&bytes);
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending
#[inline(always)]
fn rotate_scalar_sample<const FLOAT: bool>(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    channels: usize,
    sx: f64,
    sy: f64,
    filter: ResampleFilter,
    scalar_fill: f64,
) -> f64 {
    let in_bounds = sx >= 0.0 && sx < source_width as f64 && sy >= 0.0 && sy < source_height as f64;
    if !in_bounds {
        return scalar_fill;
    }

    let sample_x = sx - 0.5;
    let sample_y = sy - 0.5;
    if matches!(filter, ResampleFilter::Bicubic) {
        rotate_scalar_bicubic_sample::<FLOAT>(
            source,
            source_width,
            source_height,
            channels,
            sample_x,
            sample_y,
        )
    } else {
        rotate_scalar_bilinear_sample::<FLOAT>(
            source,
            source_width,
            source_height,
            channels,
            sample_x,
            sample_y,
        )
    }
}
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending

#[inline(always)]
fn rotate_scalar_bicubic_sample<const FLOAT: bool>(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    channels: usize,
    sample_x: f64,
    sample_y: f64,
) -> f64 {
    let floor_x = sample_x.floor() as i64;
    let floor_y = sample_y.floor() as i64;
    let base_x = floor_x - 1;
    let base_y = floor_y - 1;
    let fx = sample_x - floor_x as f64;
    let fy = sample_y - floor_y as f64;
    let mut rows = [0.0f64; 4];
    for (row, output) in rows.iter_mut().enumerate() {
        let yy = (base_y + row as i64).clamp(0, i64::from(source_height - 1)) as u32;
        let taps = [
            base_x.clamp(0, i64::from(source_width - 1)) as u32,
            (base_x + 1).clamp(0, i64::from(source_width - 1)) as u32,
            (base_x + 2).clamp(0, i64::from(source_width - 1)) as u32,
            (base_x + 3).clamp(0, i64::from(source_width - 1)) as u32,
        ];
        let read_index = |x| (yy as usize * source_width as usize + x as usize) * channels;
        *output = if FLOAT {
            rotate_cubic_horizontal_f32(
                taps.map(|x| {
                    let index = read_index(x);
                    f32::from_le_bytes([
                        source[index],
                        source[index + 1],
                        source[index + 2],
                        source[index + 3],
                    ])
                }),
                fx,
            )
        } else {
            rotate_cubic_horizontal_i32(
                taps.map(|x| {
                    let index = read_index(x);
                    i32::from_le_bytes([
                        source[index],
                        source[index + 1],
                        source[index + 2],
                        source[index + 3],
                    ])
                }),
                fx,
            )
        };
    }
    if FLOAT {
        rotate_cubic_vertical_f64_fma(rows, fy)
    } else {
        rotate_cubic_vertical_f64(rows, fy)
    }
}
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending

#[inline(always)]
fn rotate_scalar_bilinear_sample<const FLOAT: bool>(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    channels: usize,
    sample_x: f64,
    sample_y: f64,
) -> f64 {
    let floor_x = sample_x.floor() as i64;
    let floor_y = sample_y.floor() as i64;
    let x0 = floor_x.clamp(0, i64::from(source_width - 1)) as u32;
    let y0 = floor_y.clamp(0, i64::from(source_height - 1)) as u32;
    let x1 = (floor_x + 1).clamp(0, i64::from(source_width - 1)) as u32;
    let y1 = (floor_y + 1).clamp(0, i64::from(source_height - 1)) as u32;
    let fx = sample_x - floor_x as f64;
    let fy = sample_y - floor_y as f64;
    let read = |x, y| {
        let index = (y as usize * source_width as usize + x as usize) * channels;
        if FLOAT {
            f32::from_le_bytes([
                source[index],
                source[index + 1],
                source[index + 2],
                source[index + 3],
            ]) as f64
        } else {
            i32::from_le_bytes([
                source[index],
                source[index + 1],
                source[index + 2],
                source[index + 3],
            ]) as f64
        }
    };
    let p00 = read(x0, y0);
    let p10 = read(x1, y0);
    let p01 = read(x0, y1);
    let p11 = read(x1, y1);
    let horizontal_top = if FLOAT {
        f64::from((p10 as f32) - (p00 as f32)).mul_add(fx, p00)
    } else {
        let p00 = p00 as i32;
        let p10 = p10 as i32;
        f64::from(p10.wrapping_sub(p00)) * fx + f64::from(p00)
    };
    let horizontal_bottom = if FLOAT {
        f64::from((p11 as f32) - (p01 as f32)).mul_add(fx, p01)
    } else {
        let p01 = p01 as i32;
        let p11 = p11 as i32;
        f64::from(p11.wrapping_sub(p01)) * fx + f64::from(p01)
    };
    if FLOAT {
        (horizontal_bottom - horizontal_top).mul_add(fy, horizontal_top)
    } else {
        (horizontal_bottom - horizontal_top) * fy + horizontal_top
    }
}

// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending
pub(crate) fn execute<const FLOAT: bool, const FUSED: bool>(
    image: &RgbaImage,
    request: RotateRequest,
) -> Result<RgbaImage, crate::error::PilError> {
    let discrete = discrete_angle(request)
        .is_some_and(|degree| degree == 180 || request.expand || image.width() == image.height());
    if request.nearest || identity_contract(request) || discrete {
        return super::byte::execute::<Rgba<u8>, 4, false, false, FUSED, false>(image, request);
    }
    execute_filtered::<FLOAT, FUSED>(image, request)
}

// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending
fn execute_filtered<const FLOAT: bool, const FUSED: bool>(
    image: &RgbaImage,
    request: RotateRequest,
) -> Result<RgbaImage, crate::error::PilError> {
    let geometry = rotate_geometry(image.width(), image.height(), request);
    let dimensions = crate::checked_dims::CheckedDims::new(geometry.width, geometry.height, 4)?;
    let mut output = dimensions.try_alloc_buffer()?;
    rotate_arbitrary_scalar::<FLOAT, FUSED>(
        image.as_raw(),
        image.dimensions(),
        (geometry.width, geometry.height),
        4,
        geometry.affine,
        request.fill.unwrap_or((0, 0, 0, 0)),
        request.filter,
        &mut output,
    );
    crate::image_utils::typed_bytes_to_buffer::<Rgba<u8>>(dimensions, output)
}
