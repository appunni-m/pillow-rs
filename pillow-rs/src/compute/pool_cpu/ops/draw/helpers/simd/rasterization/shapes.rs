use super::super::super::clipping::{
    ClipEllipseState, arc_clip_state, chord_clip_state, chord_line_clip_state,
    for_each_clipped_ellipse_span, normalize_angles, pie_clip_state, pie_side_clip_state,
};
use super::super::super::ellipse::for_each_ellipse_span;
use super::super::DrawLayout;
use super::SimdDrawSpanWriter;
use super::spans::simd_draw_rectangle_native;
use crate::draw::{
    for_each_bresenham_point, for_each_polygon_fill_span, wide_line_polygon_points,
    wide_line_polygon_points_signed,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GenericImageView};

mod rounded_rect;
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) use rounded_rect::simd_draw_rounded_rect_native;

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_write_ellipse_spans<const VECTOR_BYTES: usize>(
    writer: &mut SimdDrawSpanWriter<VECTOR_BYTES>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    geometry_width: i32,
    color: (u8, u8, u8, u8),
) -> Result<(), PilError> {
    let mut first_error = None;
    for_each_ellipse_span(
        x0,
        y0,
        x1,
        y1,
        geometry_width,
        |span_x0, span_y, span_x1| {
            if first_error.is_none()
                && let Err(error) = writer.write(span_x0, span_y, span_x1, color)
            {
                first_error = Some(error);
            }
        },
    );
    first_error.map_or(Ok(()), Err)
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_write_clipped_ellipse_spans<const VECTOR_BYTES: usize>(
    writer: &mut SimdDrawSpanWriter<VECTOR_BYTES>,
    x0: i32,
    y0: i32,
    a: i32,
    b: i32,
    state: ClipEllipseState,
    color: (u8, u8, u8, u8),
) -> Result<(), PilError> {
    let mut first_error = None;
    for_each_clipped_ellipse_span(x0, y0, a, b, state, |span_x0, span_y, span_x1| {
        if first_error.is_none()
            && let Err(error) = writer.write(span_x0, span_y, span_x1, color)
        {
            first_error = Some(error);
        }
    });
    first_error.map_or(Ok(()), Err)
}

/// Draw an ellipse using scalar Pillow-compatible scan conversion and native
/// byte SIMD span writes.  The geometry helper emits the same ordered spans
/// as the CPU canvas; this adapter owns the destination buffer and therefore
/// preserves repeated-span blending without entering a CPU pixel loop.
// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn simd_draw_ellipse_native<
    const VECTOR_BYTES: usize,
>(
    img: &DynamicImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    alpha_blend_rgb: bool,
    layout: DrawLayout,
) -> Result<Option<DynamicImage>, PilError> {
    let channels = layout.channels;
    let image_width = img.width();
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD ellipse row stride overflow".into()))?;
    if row_bytes < 16 {
        return Ok(None);
    }

    let mut writer = SimdDrawSpanWriter::<VECTOR_BYTES>::try_new(img, layout, alpha_blend_rgb)?;

    if let Some(fill) = fill {
        let geometry_width = x1
            .checked_sub(x0)
            .and_then(|a| y1.checked_sub(y0).map(|b| a.saturating_add(b)))
            .unwrap_or(i32::MAX);
        simd_write_ellipse_spans::<VECTOR_BYTES>(
            &mut writer,
            x0,
            y0,
            x1,
            y1,
            geometry_width,
            fill,
        )?;
    }
    if let Some(outline) = outline.filter(|color| Some(*color) != fill && width != 0) {
        simd_write_ellipse_spans::<VECTOR_BYTES>(
            &mut writer,
            x0,
            y0,
            x1,
            y1,
            i32::try_from(width).unwrap_or(i32::MAX),
            outline,
        )?;
    }
    // Keep the small scalar callback above out of the generated data path if
    // no valid span was produced: this is a SIMD control-plane no-op, not an
    // implicit CPU fallback.
    let vector_blocks = writer.vector_blocks;
    let scalar_tail = writer.scalar_tail;
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(Some(img.try_clone_owned()?));
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    writer.into_image().map(Some)
}

// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn simd_draw_arc_native<
    const VECTOR_BYTES: usize,
>(
    img: &DynamicImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    start: f64,
    end: f64,
    fill: Option<(u8, u8, u8, u8)>,
    width: u32,
    alpha_blend_rgb: bool,
    layout: DrawLayout,
) -> Result<Option<DynamicImage>, PilError> {
    let channels = layout.channels;
    let image_width = img.width();
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD arc row stride overflow".into()))?;
    if row_bytes < 16 {
        return Ok(None);
    }
    let mut writer = SimdDrawSpanWriter::<VECTOR_BYTES>::try_new(img, layout, alpha_blend_rgb)?;
    let (start, end) = normalize_angles(start as f32, end as f32);
    if start + 360.0 == end {
        if let Some(fill) = fill {
            simd_write_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                x1,
                y1,
                i32::try_from(width).unwrap_or(i32::MAX),
                fill,
            )?;
        }
    } else if start != end
        && let (Some(a), Some(b)) = (x1.checked_sub(x0), y1.checked_sub(y0))
        && a >= 0
        && b >= 0
    {
        let state = arc_clip_state(a, b, i32::try_from(width).unwrap_or(i32::MAX), start, end);
        if let Some(fill) = fill {
            simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                a,
                b,
                state,
                fill,
            )?;
        }
    }

    let vector_blocks = writer.vector_blocks;
    let scalar_tail = writer.scalar_tail;
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(Some(img.try_clone_owned()?));
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    writer.into_image().map(Some)
}

// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn simd_draw_chord_native<
    const VECTOR_BYTES: usize,
>(
    img: &DynamicImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    start: f64,
    end: f64,
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    alpha_blend_rgb: bool,
    layout: DrawLayout,
) -> Result<Option<DynamicImage>, PilError> {
    let channels = layout.channels;
    let image_width = img.width();
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD chord row stride overflow".into()))?;
    if row_bytes < 16 {
        return Ok(None);
    }
    let mut writer = SimdDrawSpanWriter::<VECTOR_BYTES>::try_new(img, layout, alpha_blend_rgb)?;
    let (start, end) = normalize_angles(start as f32, end as f32);
    let dimensions = x1
        .checked_sub(x0)
        .zip(y1.checked_sub(y0))
        .filter(|(a, b)| *a >= 0 && *b >= 0);
    if start + 360.0 == end {
        if let Some(fill) = fill {
            let geometry_width = x1
                .checked_sub(x0)
                .and_then(|a| y1.checked_sub(y0).map(|b| a.saturating_add(b)))
                .unwrap_or(i32::MAX);
            simd_write_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                x1,
                y1,
                geometry_width,
                fill,
            )?;
        }
        if let Some(outline) = outline.filter(|color| Some(*color) != fill && width != 0) {
            simd_write_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                x1,
                y1,
                i32::try_from(width).unwrap_or(i32::MAX),
                outline,
            )?;
        }
    } else if start != end
        && let Some((a, b)) = dimensions
    {
        if let Some(fill) = fill {
            let state = chord_clip_state(a, b, a.saturating_add(b).saturating_add(1), start, end);
            simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                a,
                b,
                state,
                fill,
            )?;
        }
        if let Some(outline) = outline.filter(|color| Some(*color) != fill && width != 0) {
            let width = i32::try_from(width).unwrap_or(i32::MAX);
            let line_state = chord_line_clip_state(a, b, width, start, end);
            simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                a,
                b,
                line_state,
                outline,
            )?;
            let arc_state = chord_clip_state(a, b, width, start, end);
            simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                a,
                b,
                arc_state,
                outline,
            )?;
        }
    }

    let vector_blocks = writer.vector_blocks;
    let scalar_tail = writer.scalar_tail;
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(Some(img.try_clone_owned()?));
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    writer.into_image().map(Some)
}

// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn simd_draw_pieslice_native<
    const VECTOR_BYTES: usize,
>(
    img: &DynamicImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    start: f64,
    end: f64,
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    alpha_blend_rgb: bool,
    layout: DrawLayout,
) -> Result<Option<DynamicImage>, PilError> {
    let channels = layout.channels;
    let image_width = img.width();
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD pieslice row stride overflow".into()))?;
    if row_bytes < 16 {
        return Ok(None);
    }
    let mut writer = SimdDrawSpanWriter::<VECTOR_BYTES>::try_new(img, layout, alpha_blend_rgb)?;
    let (start, end) = normalize_angles(start as f32, end as f32);
    let dimensions = x1
        .checked_sub(x0)
        .zip(y1.checked_sub(y0))
        .filter(|(a, b)| *a >= 0 && *b >= 0);
    if start + 360.0 == end {
        if let Some(fill) = fill {
            let geometry_width = x1
                .checked_sub(x0)
                .and_then(|a| y1.checked_sub(y0).map(|b| a.saturating_add(b)))
                .unwrap_or(i32::MAX);
            simd_write_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                x1,
                y1,
                geometry_width,
                fill,
            )?;
        }
        if let Some(outline) = outline.filter(|color| Some(*color) != fill && width != 0) {
            simd_write_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                x1,
                y1,
                i32::try_from(width).unwrap_or(i32::MAX),
                outline,
            )?;
        }
    } else if start != end
        && let Some((a, b)) = dimensions
    {
        if let Some(fill) = fill {
            let state = pie_clip_state(a, b, a.saturating_add(b), start, end);
            simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(
                &mut writer,
                x0,
                y0,
                a,
                b,
                state,
                fill,
            )?;
        }
        if let Some(outline) = outline.filter(|color| Some(*color) != fill && width != 0) {
            simd_write_pieslice_outline::<VECTOR_BYTES>(
                &mut writer,
                (x0, y0, x1, y1),
                (a, b),
                (start, end),
                width,
                outline,
            )?;
        }
    }

    let vector_blocks = writer.vector_blocks;
    let scalar_tail = writer.scalar_tail;
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(Some(img.try_clone_owned()?));
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    writer.into_image().map(Some)
}

// VERIFY: source=reviewed@2026-12-15; allocation=stack-only; parity=pending; benchmark=pending
fn simd_write_pieslice_outline<const VECTOR_BYTES: usize>(
    writer: &mut SimdDrawSpanWriter<VECTOR_BYTES>,
    bounds: (i32, i32, i32, i32),
    dimensions: (i32, i32),
    angles: (f32, f32),
    width: u32,
    outline: (u8, u8, u8, u8),
) -> Result<(), PilError> {
    let (x0, y0, x1, y1) = bounds;
    let (a, b) = dimensions;
    let (start, end) = angles;
    let width = i32::try_from(width).unwrap_or(i32::MAX);
    for angle in [start, end] {
        let state = pie_side_clip_state(a, b, width, angle);
        simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(writer, x0, y0, a, b, state, outline)?;
    }
    let center_x = ((f64::from(x0) + f64::from(x1) - f64::from(width)) / 2.0).round() as i32;
    let center_y = ((f64::from(y0) + f64::from(y1) - f64::from(width)) / 2.0).round() as i32;
    simd_write_ellipse_spans::<VECTOR_BYTES>(
        writer,
        center_x,
        center_y,
        center_x.saturating_add(width - 1),
        center_y.saturating_add(width - 1),
        width.saturating_mul(2).saturating_sub(2),
        outline,
    )?;
    let state = pie_clip_state(a, b, width, start, end);
    simd_write_clipped_ellipse_spans::<VECTOR_BYTES>(writer, x0, y0, a, b, state, outline)?;
    Ok(())
}

// VERIFY: source=reviewed@2026-12-12; allocation=stack-only; parity=pending; benchmark=pending
fn simd_write_rect_spans<const VECTOR_BYTES: usize>(
    writer: &mut SimdDrawSpanWriter<VECTOR_BYTES>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: (u8, u8, u8, u8),
) -> Result<(), PilError> {
    let first_row = i64::from(y0).max(0);
    let last_row = i64::from(y1).min(i64::from(writer.image_height) - 1);
    if first_row > last_row {
        return Ok(());
    }
    for row in first_row..=last_row {
        // The range is bounded by the original i32 `y1`, so this cast is exact.
        writer.write(x0, row as i32, x1, color)?;
    }
    Ok(())
}

struct PolygonFillIntervals {
    spans: Vec<(i32, i32, i32)>,
}

impl PolygonFillIntervals {
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn try_new(
        points: &[(i32, i32)],
        image_width: u32,
        image_height: u32,
    ) -> Result<Self, PilError> {
        let mut spans = Vec::new();
        let mut allocation_error = None;
        for_each_polygon_fill_span(points, image_width, image_height, |x0, x1, y| {
            if allocation_error.is_some() {
                return;
            }
            if spans.len() == spans.capacity()
                && let Err(error) = spans.try_reserve(1)
            {
                allocation_error = Some(PilError::MemoryError(error.to_string()));
                return;
            }
            spans.push((y, x0, x1));
        })?;
        if let Some(error) = allocation_error {
            return Err(error);
        }

        spans.sort_unstable();
        let mut merged_len = 0;
        for read in 0..spans.len() {
            let (y, x0, x1) = spans[read];
            if merged_len != 0 {
                let last = spans[merged_len - 1];
                if last.0 == y && x0 <= last.2.saturating_add(1) {
                    spans[merged_len - 1].2 = last.2.max(x1);
                    continue;
                }
            }
            spans[merged_len] = (y, x0, x1);
            merged_len += 1;
        }
        spans.truncate(merged_len);
        Ok(Self { spans })
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn row(&self, y: i32) -> impl Iterator<Item = (i32, i32)> + '_ {
        let start = self.spans.partition_point(|(row, _, _)| *row < y);
        let end = self.spans.partition_point(|(row, _, _)| *row <= y);
        self.spans[start..end].iter().map(|&(_, x0, x1)| (x0, x1))
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn polygon_fill_intervals(
    points: &[(i32, i32)],
    image_width: u32,
    image_height: u32,
) -> Result<PolygonFillIntervals, PilError> {
    PolygonFillIntervals::try_new(points, image_width, image_height)
}

// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn simd_draw_polygon_native<
    const VECTOR_BYTES: usize,
>(
    img: &DynamicImage,
    points: &[(i32, i32)],
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    outline_width: Option<i32>,
    alpha_blend_rgb: bool,
    layout: DrawLayout,
) -> Result<Option<DynamicImage>, PilError> {
    let channels = layout.channels;
    let (image_width, image_height) = img.dimensions();
    let row_bytes = (image_width as usize)
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("SIMD polygon row stride overflow".into()))?;
    if row_bytes < 16 {
        return Ok(None);
    }

    let mut writer = SimdDrawSpanWriter::<VECTOR_BYTES>::try_new(img, layout, alpha_blend_rgb)?;
    let mut first_error = None;
    if let Some(fill) = fill {
        for_each_polygon_fill_span(points, image_width, image_height, |x0, x1, y| {
            if first_error.is_none()
                && let Err(error) = writer.write(x0, y, x1, fill)
            {
                first_error = Some(error);
            }
        })?;
    }

    // Pillow masks a wide polygon outline against the filled polygon. Keep
    // that mask as compact row intervals rather than materializing a second
    // full-frame image. Stroke spans are still emitted in edge order, so
    // repeated writes and RGB alpha blending retain CPU ordering.
    if let Some(outline) =
        outline.filter(|color| Some(*color) != fill && (width != 0 || outline_width.is_some()))
    {
        let mask = polygon_fill_intervals(points, image_width, image_height)?;
        for index in 0..points.len() {
            let (x0, y0) = points[index];
            let (x1, y1) = points[(index + 1) % points.len()];
            if outline_width == Some(1) || (outline_width.is_none() && width == 1) {
                for_each_bresenham_point(x0, y0, x1, y1, |x, y| {
                    if first_error.is_none()
                        && let Err(error) = writer.write(x, y, x, outline)
                    {
                        first_error = Some(error);
                    }
                });
                continue;
            }

            let stroke_points = match outline_width {
                Some(stroke_width) => wide_line_polygon_points_signed(x0, y0, x1, y1, stroke_width),
                None => {
                    let stroke_width = width.saturating_mul(2).saturating_sub(1);
                    wide_line_polygon_points(x0, y0, x1, y1, stroke_width)
                }
            };
            if let Some(stroke_points) = stroke_points {
                for_each_polygon_fill_span(
                    &stroke_points,
                    image_width,
                    image_height,
                    |span_x0, span_x1, y| {
                        if first_error.is_some() {
                            return;
                        }
                        for (mask_x0, mask_x1) in mask.row(y) {
                            let clipped_x0 = span_x0.max(mask_x0);
                            let clipped_x1 = span_x1.min(mask_x1);
                            if clipped_x0 <= clipped_x1
                                && let Err(error) = writer.write(clipped_x0, y, clipped_x1, outline)
                            {
                                first_error = Some(error);
                                break;
                            }
                        }
                    },
                )?;
            } else if first_error.is_none()
                && let Err(error) = writer.write(x0, y0, x0, outline)
            {
                first_error = Some(error);
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }

    let vector_blocks = writer.vector_blocks;
    let scalar_tail = writer.scalar_tail;
    if vector_blocks == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return Ok(Some(img.try_clone_owned()?));
    }
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    writer.into_image().map(Some)
}
