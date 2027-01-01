use super::arcs::{draw_arc_on_canvas, draw_pieslice_on_canvas};
use super::ellipse::draw_ellipse_on_canvas;
use super::primitives::draw_rect_on_canvas;
use crate::draw::DrawCanvas;

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
/// Draw a rounded rectangle into an already-owned native canvas.
///
/// Keeping the canvas ownership outside this routine is what lets a run of
/// draw operations share one full-frame clone while preserving their public
/// order and per-shape compositing behavior.
pub(super) fn draw_rounded_rect_on_canvas<C: DrawCanvas>(
    canvas: &mut C,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: f64,
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
) {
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
        draw_ellipse_on_canvas(canvas, x0, y0, x1, y1, fill, outline, width);
        return;
    }
    if diameter == 0.0 {
        draw_rect_on_canvas(canvas, x0, y0, x1, y1, fill, outline, width);
        return;
    }

    let radius = (diameter / 2.0).floor() as i32;
    let (corner_storage, corner_count) =
        rounded_rect_corners(x0, y0, x1, y1, diameter, full_x, full_y);
    let corners = &corner_storage[..corner_count];

    if let Some(fill_color) = fill {
        draw_rounded_rect_fill(
            canvas, x0, y0, x1, y1, radius, full_x, full_y, corners, fill_color,
        );
    }
    if let Some(outline_color) = outline.filter(|color| Some(*color) != fill && width != 0) {
        draw_rounded_rect_outline(
            canvas,
            x0,
            y0,
            x1,
            y1,
            radius,
            full_x,
            full_y,
            corners,
            outline_color,
            width,
        );
    }
}

type RoundedCorner = (i32, i32, i32, i32, f64, f64);
const EMPTY_CORNER: RoundedCorner = (0, 0, 0, 0, 0.0, 0.0);

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn rounded_rect_corners(
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    diameter: f64,
    full_x: bool,
    full_y: bool,
) -> ([RoundedCorner; 4], usize) {
    if full_x {
        (
            [
                (
                    x0,
                    y0,
                    (f64::from(x0) + diameter) as i32,
                    (f64::from(y0) + diameter) as i32,
                    180.0,
                    360.0,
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
                    90.0,
                    270.0,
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
                    180.0,
                    270.0,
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

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn draw_rounded_rect_fill<C: DrawCanvas>(
    canvas: &mut C,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: i32,
    full_x: bool,
    full_y: bool,
    corners: &[RoundedCorner],
    fill_color: (u8, u8, u8, u8),
) {
    for &(left, top, right, bottom, start, end) in corners {
        draw_pieslice_on_canvas(
            canvas,
            left,
            top,
            right,
            bottom,
            start,
            end,
            Some(fill_color),
            None,
            1,
        );
    }
    if full_x {
        draw_rect_on_canvas(
            canvas,
            x0,
            y0 + radius + 1,
            x1,
            y1 - radius - 1,
            Some(fill_color),
            None,
            1,
        );
    } else if x1 - radius - 1 > x0 + radius {
        draw_rect_on_canvas(
            canvas,
            x0 + radius + 1,
            y0,
            x1 - radius - 1,
            y1,
            Some(fill_color),
            None,
            1,
        );
    }
    if !full_x && !full_y {
        draw_rect_on_canvas(
            canvas,
            x0,
            y0 + radius + 1,
            x0 + radius,
            y1 - radius - 1,
            Some(fill_color),
            None,
            1,
        );
        draw_rect_on_canvas(
            canvas,
            x1 - radius,
            y0 + radius + 1,
            x1,
            y1 - radius - 1,
            Some(fill_color),
            None,
            1,
        );
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn draw_rounded_rect_outline<C: DrawCanvas>(
    canvas: &mut C,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: i32,
    full_x: bool,
    full_y: bool,
    corners: &[RoundedCorner],
    outline_color: (u8, u8, u8, u8),
    width: u32,
) {
    for &(left, top, right, bottom, start, end) in corners {
        draw_arc_on_canvas(
            canvas,
            left,
            top,
            right,
            bottom,
            start,
            end,
            outline_color,
            width,
        );
    }
    let width = i32::try_from(width).unwrap_or(i32::MAX);
    if !full_x {
        draw_rect_on_canvas(
            canvas,
            x0 + radius + 1,
            y0,
            x1 - radius - 1,
            y0.saturating_add(width - 1),
            Some(outline_color),
            None,
            1,
        );
        draw_rect_on_canvas(
            canvas,
            x0 + radius + 1,
            y1.saturating_sub(width - 1),
            x1 - radius - 1,
            y1,
            Some(outline_color),
            None,
            1,
        );
    }
    if !full_y {
        draw_rect_on_canvas(
            canvas,
            x0,
            y0 + radius + 1,
            x0.saturating_add(width - 1),
            y1 - radius - 1,
            Some(outline_color),
            None,
            1,
        );
        draw_rect_on_canvas(
            canvas,
            x1.saturating_sub(width - 1),
            y0 + radius + 1,
            x1,
            y1 - radius - 1,
            Some(outline_color),
            None,
            1,
        );
    }
}
