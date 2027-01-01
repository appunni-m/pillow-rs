use super::rasterization::{
    simd_draw_arc_native, simd_draw_chord_native, simd_draw_ellipse_native, simd_draw_line_native,
    simd_draw_pieslice_native, simd_draw_points_native, simd_draw_polygon_native,
    simd_draw_rectangle_native, simd_draw_rounded_rect_native,
};
use super::{DrawLayout, has_visible_draw_rectangle, valid_draw_rectangle};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
pub(super) fn execute<const VECTOR_BYTES: usize>(
    image: &DynamicImage,
    ops: &[PipelineOp],
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    if (VECTOR_BYTES == 64) != layout.avx512f_token().is_some() {
        return Err(PilError::InternalError(
            "Draw vector width does not match its admitted architecture".into(),
        ));
    }
    let mut output = image.try_clone_owned()?;
    for op in ops {
        output = match op {
            PipelineOp::DrawLine { .. } => simd_draw_line::<VECTOR_BYTES>(&output, op, layout)?,
            PipelineOp::DrawPoint { .. } => simd_draw_point::<VECTOR_BYTES>(&output, op, layout)?,
            PipelineOp::DrawRectangle { .. } => {
                simd_draw_rectangle::<VECTOR_BYTES>(&output, op, layout)?
            }
            PipelineOp::DrawPolygon { .. } => {
                simd_draw_polygon::<VECTOR_BYTES>(&output, op, layout)?
            }
            PipelineOp::DrawRoundedRect { .. } => {
                simd_draw_rounded_rect::<VECTOR_BYTES>(&output, op, layout)?
            }
            PipelineOp::DrawEllipse { .. } => {
                simd_draw_ellipse::<VECTOR_BYTES>(&output, op, layout)?
            }
            PipelineOp::DrawCircle { .. } => simd_draw_circle::<VECTOR_BYTES>(&output, op, layout)?,
            PipelineOp::DrawArc { .. } => simd_draw_arc::<VECTOR_BYTES>(&output, op, layout)?,
            PipelineOp::DrawChord { .. } => simd_draw_chord::<VECTOR_BYTES>(&output, op, layout)?,
            PipelineOp::DrawPieslice { .. } => {
                simd_draw_pieslice::<VECTOR_BYTES>(&output, op, layout)?
            }
            _ => return Err(PilError::ValueError("expected Draw operation".into())),
        };
    }
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn vector_strategy_mismatch(operation: &'static str) -> PilError {
    PilError::InternalError(format!(
        "Draw {operation} vector strategy did not satisfy its prepared eligibility contract"
    ))
}
/// Draw a width-one line directly in the destination's native byte layout.
/// Geometry, clipping, and layout admission are scalar control work; contiguous
/// raster runs are filled/blended by the masked `u8x16` kernel.  Wide and typed
/// lines are rejected by preflight so they cannot silently enter the CPU draw
/// adapter.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_line<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawLine {
        x0,
        y0,
        x1,
        y1,
        fill,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawLine op".into()));
    };
    simd_draw_line_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *fill,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawLine"))
}

/// Draw one or more points through the destination's native byte layout.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_point<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawPoint {
        points,
        fill,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawPoint op".into()));
    };
    simd_draw_points_native::<VECTOR_BYTES>(img, points, *fill, *alpha_blend_rgb, layout)?
        .ok_or_else(|| vector_strategy_mismatch("DrawPoint"))
}

/// Draw a rectangle with scalar edge geometry and native-byte SIMD spans.
///
/// The outline's placement and clipping follow the CPU Pillow-compatible
/// primitive. Horizontal and one-pixel vertical spans use masked vector
/// stores, so the adapter never delegates a supported rectangle to the CPU
/// draw canvas or widens its samples through RGBA.
// VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
fn simd_draw_rectangle<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawRectangle {
        x0,
        y0,
        x1,
        y1,
        fill,
        outline,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawRectangle op".into()));
    };
    if layout.channels != 0
        && valid_draw_rectangle(*x0, *y0, *x1, *y1)
        && !has_visible_draw_rectangle(
            img.width(),
            img.height(),
            *x0,
            *y0,
            *x1,
            *y1,
            *fill,
            *outline,
            *width,
        )
    {
        // A valid native-layout rectangle can be a public no-op (for example,
        // ImageDraw on L with both inks omitted) or can lie completely outside
        // the canvas. No pixel data needs a vector kernel in that case, but it
        // is still a SIMD control-plane result rather than a CPU fallback.
        crate::compute::record_pipeline_operation_path("scalar-control");
        return img.try_clone_owned();
    }
    simd_draw_rectangle_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *fill,
        *outline,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawRectangle"))
}

/// Draw a polygon through Pillow's scalar scanline geometry and native SIMD
/// span writes. The kernel keeps Pillow's fill mask for polygon strokes and
/// preserves the ordered edge writes for alpha-blended RGB layouts.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_polygon<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawPolygon {
        points,
        fill,
        outline,
        width,
        outline_width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawPolygon op".into()));
    };
    simd_draw_polygon_native::<VECTOR_BYTES>(
        img,
        points,
        *fill,
        *outline,
        *width,
        *outline_width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawPolygon"))
}

/// Draw a rounded rectangle using scalar corner geometry and native SIMD
/// spans for fills, arcs, and straight edge sections.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_rounded_rect<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawRoundedRect {
        x0,
        y0,
        x1,
        y1,
        radius,
        fill,
        outline,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawRoundedRect op".into()));
    };
    simd_draw_rounded_rect_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *radius,
        *fill,
        *outline,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawRoundedRect"))
}

/// Draw an ellipse through the scalar geometry/SIMD span split.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_ellipse<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawEllipse {
        x0,
        y0,
        x1,
        y1,
        fill,
        outline,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawEllipse op".into()));
    };
    simd_draw_ellipse_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *fill,
        *outline,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawEllipse"))
}

/// Draw a circle through the ellipse scan converter and native SIMD spans.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_circle<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawCircle {
        cx,
        cy,
        radius,
        fill,
        outline,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawCircle op".into()));
    };
    simd_draw_ellipse_native::<VECTOR_BYTES>(
        img,
        cx.saturating_sub(*radius),
        cy.saturating_sub(*radius),
        cx.saturating_add(*radius),
        cy.saturating_add(*radius),
        *fill,
        *outline,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawCircle"))
}

/// Draw an arc through scalar clipping and native SIMD span writes.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_arc<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawArc {
        x0,
        y0,
        x1,
        y1,
        start,
        end,
        fill,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawArc op".into()));
    };
    simd_draw_arc_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *start,
        *end,
        *fill,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawArc"))
}

/// Draw a chord through scalar clipping and native SIMD span writes.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_chord<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawChord {
        x0,
        y0,
        x1,
        y1,
        start,
        end,
        fill,
        outline,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawChord op".into()));
    };
    simd_draw_chord_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *start,
        *end,
        *fill,
        *outline,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawChord"))
}

/// Draw a pieslice through scalar clipping and native SIMD span writes.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn simd_draw_pieslice<const VECTOR_BYTES: usize>(
    img: &DynamicImage,
    op: &PipelineOp,
    layout: DrawLayout,
) -> Result<DynamicImage, PilError> {
    let PipelineOp::DrawPieslice {
        x0,
        y0,
        x1,
        y1,
        start,
        end,
        fill,
        outline,
        width,
        alpha_blend_rgb,
    } = op
    else {
        return Err(PilError::ValueError("expected DrawPieslice op".into()));
    };
    simd_draw_pieslice_native::<VECTOR_BYTES>(
        img,
        *x0,
        *y0,
        *x1,
        *y1,
        *start,
        *end,
        *fill,
        *outline,
        *width,
        *alpha_blend_rgb,
        layout,
    )?
    .ok_or_else(|| vector_strategy_mismatch("DrawPieslice"))
}
