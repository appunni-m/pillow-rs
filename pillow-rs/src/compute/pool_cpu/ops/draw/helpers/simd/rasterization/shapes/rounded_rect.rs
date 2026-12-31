//! Rounded-rectangle SIMD span preparation and drawing.

use super::super::super::super::clipping::{arc_clip_state, pie_clip_state};
use super::super::super::DrawLayout;
use super::{
    SimdDrawSpanWriter, simd_draw_ellipse_native, simd_draw_rectangle_native,
    simd_write_clipped_ellipse_spans, simd_write_rect_spans,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GenericImageView};

type RoundedRectCorner = (i32, i32, i32, i32, f32, f32);
const EMPTY_CORNER: RoundedRectCorner = (0, 0, 0, 0, 0.0, 0.0);

struct RoundedRectSpanGeometry {
    corners: [RoundedRectCorner; 4],
    corner_count: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: i32,
    full_x: bool,
    full_y: bool,
}

enum RoundedRectGeometry {
    Ellipse,
    Rectangle,
    Spans(RoundedRectSpanGeometry),
}

// VERIFY: source=reviewed@2026-12-12; allocation=stack-only; parity=pending; benchmark=pending
fn write_rounded_rect_fill<const VECTOR_BYTES: usize>(
    writer: &mut SimdDrawSpanWriter<VECTOR_BYTES>,
    geometry: &RoundedRectSpanGeometry,
    fill: (u8, u8, u8, u8),
) -> Result<(), PilError> {
    for &(left, top, right, bottom, start, end) in &geometry.corners[..geometry.corner_count] {
        let a = right.saturating_sub(left);
        let b = bottom.saturating_sub(top);
        let state = pie_clip_state(a, b, a.saturating_add(b), start, end);
        simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(writer, left, top, a, b, state, fill)?;
    }
    if geometry.full_x {
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x0,
            geometry.y0.saturating_add(geometry.radius + 1),
            geometry.x1,
            geometry.y1.saturating_sub(geometry.radius + 1),
            fill,
        )?;
    } else if geometry.x1 - geometry.radius - 1 > geometry.x0 + geometry.radius {
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x0.saturating_add(geometry.radius + 1),
            geometry.y0,
            geometry.x1.saturating_sub(geometry.radius + 1),
            geometry.y1,
            fill,
        )?;
    }
    if !geometry.full_x && !geometry.full_y {
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x0,
            geometry.y0.saturating_add(geometry.radius + 1),
            geometry.x0.saturating_add(geometry.radius),
            geometry.y1.saturating_sub(geometry.radius + 1),
            fill,
        )?;
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x1.saturating_sub(geometry.radius),
            geometry.y0.saturating_add(geometry.radius + 1),
            geometry.x1,
            geometry.y1.saturating_sub(geometry.radius + 1),
            fill,
        )?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn write_rounded_rect_outline<const VECTOR_BYTES: usize>(
    writer: &mut SimdDrawSpanWriter<VECTOR_BYTES>,
    geometry: &RoundedRectSpanGeometry,
    width: i32,
    outline: (u8, u8, u8, u8),
) -> Result<(), PilError> {
    for &(left, top, right, bottom, start, end) in &geometry.corners {
        let a = right.saturating_sub(left);
        let b = bottom.saturating_sub(top);
        let state = arc_clip_state(a, b, width, start, end);
        simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(writer, left, top, a, b, state, outline)?;
    }
    if !geometry.full_x {
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x0.saturating_add(geometry.radius + 1),
            geometry.y0,
            geometry.x1.saturating_sub(geometry.radius + 1),
            geometry.y0.saturating_add(width - 1),
            outline,
        )?;
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x0.saturating_add(geometry.radius + 1),
            geometry.y1.saturating_sub(width - 1),
            geometry.x1.saturating_sub(geometry.radius + 1),
            geometry.y1,
            outline,
        )?;
    }
    if !geometry.full_y {
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x0,
            geometry.y0.saturating_add(geometry.radius + 1),
            geometry.x0.saturating_add(width - 1),
            geometry.y1.saturating_sub(geometry.radius + 1),
            outline,
        )?;
        simd_write_rect_spans::<VECTOR_BYTES>(
            writer,
            geometry.x1.saturating_sub(width - 1),
            geometry.y0.saturating_add(geometry.radius + 1),
            geometry.x1,
            geometry.y1.saturating_sub(geometry.radius + 1),
            outline,
        )?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn rounded_rect_corners(
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    diameter: f64,
    full_x: bool,
    full_y: bool,
) -> ([RoundedRectCorner; 4], usize) {
    if full_x {
        (
            [
                (
                    x0,
                    y0,
                    (f64::from(x0) + diameter) as i32,
                    (f64::from(y0) + diameter) as i32,
                    180.0_f32,
                    360.0_f32,
                ),
                (
                    x0,
                    (f64::from(y1) - diameter) as i32,
                    (f64::from(x0) + diameter) as i32,
                    y1,
                    0.0,
                    180.0,
                ),
                EMPTY_CORNER,
                EMPTY_CORNER,
            ],
            2,
        )
    } else if full_y {
        (
            [
                (
                    x0,
                    y0,
                    (f64::from(x0) + diameter) as i32,
                    (f64::from(y0) + diameter) as i32,
                    90.0_f32,
                    270.0_f32,
                ),
                (
                    (f64::from(x1) - diameter) as i32,
                    y0,
                    x1,
                    (f64::from(y0) + diameter) as i32,
                    270.0,
                    90.0,
                ),
                EMPTY_CORNER,
                EMPTY_CORNER,
            ],
            2,
        )
    } else {
        (
            [
                (
                    x0,
                    y0,
                    (f64::from(x0) + diameter) as i32,
                    (f64::from(y0) + diameter) as i32,
                    180.0_f32,
                    270.0_f32,
                ),
                (
                    (f64::from(x1) - diameter) as i32,
                    y0,
                    x1,
                    (f64::from(y0) + diameter) as i32,
                    270.0,
                    360.0,
                ),
                (
                    (f64::from(x1) - diameter) as i32,
                    (f64::from(y1) - diameter) as i32,
                    x1,
                    y1,
                    0.0,
                    90.0,
                ),
                (
                    x0,
                    (f64::from(y1) - diameter) as i32,
                    (f64::from(x0) + diameter) as i32,
                    y1,
                    90.0,
                    180.0,
                ),
            ],
            4,
        )
    }
}
// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn rounded_rect_geometry(x0: i32, y0: i32, x1: i32, y1: i32, radius: f64) -> RoundedRectGeometry {
    let mut diameter = radius * 2.0;
    let width_span = f64::from(x1) - f64::from(x0);
    let height_span = f64::from(y1) - f64::from(y0);
    let full_x = diameter >= width_span - 1.0;
    if full_x {
        diameter = width_span;
    }
    let full_y = diameter >= height_span - 1.0;
    if full_y {
        diameter = height_span;
    }
    if full_x && full_y {
        return RoundedRectGeometry::Ellipse;
    }
    if diameter == 0.0 {
        return RoundedRectGeometry::Rectangle;
    }

    let radius = (diameter / 2.0).floor() as i32;
    let (corners, corner_count) = rounded_rect_corners(x0, y0, x1, y1, diameter, full_x, full_y);
    RoundedRectGeometry::Spans(RoundedRectSpanGeometry {
        corners,
        corner_count,
        x0,
        y0,
        x1,
        y1,
        radius,
        full_x,
        full_y,
    })
}

// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
fn draw_rounded_rect_spans<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    layout: DrawLayout,
    geometry: &RoundedRectSpanGeometry,
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    alpha_blend_rgb: bool,
) -> Result<Option<DynamicImage>, PilError> {
    let mut writer = SimdDrawSpanWriter::<VECTOR_BYTES>::try_new(img, layout, alpha_blend_rgb)?;
    if let Some(fill) = fill {
        write_rounded_rect_fill::<VECTOR_BYTES>(&mut writer, geometry, fill)?;
    }
    if let Some(outline) = outline.filter(|color| Some(*color) != fill && width != 0) {
        let width = i32::try_from(width).unwrap_or(i32::MAX);
        write_rounded_rect_outline::<VECTOR_BYTES>(&mut writer, geometry, width, outline)?;
    }
    if writer.vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(Some(img.try_clone_owned()?));
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(writer.vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(writer.scalar_tail);
    writer.into_image().map(Some)
}

// VERIFY: source=reviewed@2026-12-12; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn simd_draw_rounded_rect_native<
    const VECTOR_BYTES: usize,
>(
    img: &DynamicImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: f64,
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    alpha_blend_rgb: bool,
    layout: DrawLayout,
) -> Result<Option<DynamicImage>, PilError> {
    let channels = layout.channels;
    let image_width = img.dimensions().0;
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| {
            PilError::InternalError("SIMD rounded rectangle row stride overflow".into())
        })?;
    if row_bytes < 16 || x1 < x0 || y1 < y0 || !radius.is_finite() || radius < 0.0 {
        return Ok(None);
    }

    match rounded_rect_geometry(x0, y0, x1, y1, radius) {
        RoundedRectGeometry::Ellipse => simd_draw_ellipse_native::<VECTOR_BYTES>(
            img,
            x0,
            y0,
            x1,
            y1,
            fill,
            outline,
            width,
            alpha_blend_rgb,
            layout,
        ),
        RoundedRectGeometry::Rectangle => simd_draw_rectangle_native::<VECTOR_BYTES>(
            img,
            x0,
            y0,
            x1,
            y1,
            fill,
            outline,
            width,
            alpha_blend_rgb,
            layout,
        ),
        RoundedRectGeometry::Spans(geometry) => draw_rounded_rect_spans::<VECTOR_BYTES>(
            img,
            layout,
            &geometry,
            fill,
            outline,
            width,
            alpha_blend_rgb,
        ),
    }
}
