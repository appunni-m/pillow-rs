use super::primitives::draw_line_on_canvas;
use crate::draw::{
    DrawCanvas, bresenham_line, plot, scanline_polygon_fill, wide_line_polygon_points_signed,
};

pub(super) struct BinaryMask {
    width: u32,
    height: u32,
    pixels: Vec<bool>,
}

impl BinaryMask {
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn try_new(width: u32, height: u32) -> Result<Self, crate::error::PilError> {
        let pixel_count = usize::try_from(width)
            .ok()
            .and_then(|width| {
                usize::try_from(height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .ok_or_else(|| {
                crate::error::PilError::DimensionError("Draw mask extent overflow".into())
            })?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(pixel_count)
            .map_err(|error| crate::error::PilError::MemoryError(error.to_string()))?;
        pixels.resize(pixel_count, false);
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn contains(&self, x: u32, y: u32) -> bool {
        self.pixels[y as usize * self.width as usize + x as usize]
    }
}

impl DrawCanvas for BinaryMask {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn width(&self) -> u32 {
        self.width
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn height(&self) -> u32 {
        self.height
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn put_rgba(&mut self, x: u32, y: u32, _color: [u8; 4]) {
        self.pixels[y as usize * self.width as usize + x as usize] = true;
    }
}

pub(super) struct MaskedCanvas<'a, C> {
    canvas: &'a mut C,
    mask: &'a BinaryMask,
}

impl<C: DrawCanvas> DrawCanvas for MaskedCanvas<'_, C> {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn width(&self) -> u32 {
        self.canvas.width()
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn height(&self) -> u32 {
        self.canvas.height()
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn put_rgba(&mut self, x: u32, y: u32, color: [u8; 4]) {
        if self.mask.contains(x, y) {
            self.canvas.put_rgba(x, y, color);
        }
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
/// Draw a polygon directly on a canvas.
pub(super) fn draw_polygon_on_canvas<C: DrawCanvas>(
    canvas: &mut C,
    points: &[(i32, i32)],
    fill: Option<(u8, u8, u8, u8)>,
    outline: Option<(u8, u8, u8, u8)>,
    width: u32,
    outline_width: Option<i32>,
) -> Result<(), crate::error::PilError> {
    let (img_w, img_h) = (canvas.width(), canvas.height());
    if points.is_empty() {
        return Ok(());
    }

    if let Some(fc) = fill {
        scanline_polygon_fill(canvas, points, fc, img_w, img_h, false)?;
    }

    let Some(outline_color) =
        outline.filter(|color| Some(*color) != fill && (width != 0 || outline_width.is_some()))
    else {
        return Ok(());
    };
    if let Some(outline_width) = outline_width {
        draw_polygon_outline_with_signed_width(
            canvas,
            points,
            outline_color,
            outline_width,
            img_w,
            img_h,
        )?;
        return Ok(());
    }
    if width == 1 {
        for index in 0..points.len() {
            let (x0, y0) = points[index];
            let (x1, y1) = points[(index + 1) % points.len()];
            bresenham_line(canvas, x0, y0, x1, y1, outline_color, img_w, img_h, false);
        }
        return Ok(());
    }

    // ImageDraw.polygon masks a double-width outline with the filled polygon
    // so the requested stroke grows inward instead of expanding the shape.
    let mut mask = BinaryMask::try_new(img_w, img_h)?;
    scanline_polygon_fill(&mut mask, points, (255, 255, 255, 255), img_w, img_h, false)?;
    let stroke_width = width.saturating_mul(2).saturating_sub(1);
    for index in 0..points.len() {
        let (x0, y0) = points[index];
        let (x1, y1) = points[(index + 1) % points.len()];
        if x0 == x1 && y0 == y1 {
            plot(canvas, x0, y0, outline_color, img_w, img_h, false);
            continue;
        }
        let mut masked = MaskedCanvas {
            canvas,
            mask: &mask,
        };
        draw_line_on_canvas(&mut masked, x0, y0, x1, y1, outline_color, stroke_width)?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn draw_polygon_outline_with_signed_width<C: DrawCanvas>(
    canvas: &mut C,
    points: &[(i32, i32)],
    color: (u8, u8, u8, u8),
    width: i32,
    image_width: u32,
    image_height: u32,
) -> Result<(), crate::error::PilError> {
    if width == 1 {
        for index in 0..points.len() {
            let (x0, y0) = points[index];
            let (x1, y1) = points[(index + 1) % points.len()];
            bresenham_line(
                canvas,
                x0,
                y0,
                x1,
                y1,
                color,
                image_width,
                image_height,
                false,
            );
        }
        return Ok(());
    }

    let mut mask = BinaryMask::try_new(image_width, image_height)?;
    scanline_polygon_fill(
        &mut mask,
        points,
        (255, 255, 255, 255),
        image_width,
        image_height,
        false,
    )?;
    for index in 0..points.len() {
        let (x0, y0) = points[index];
        let (x1, y1) = points[(index + 1) % points.len()];
        let Some(stroke_points) = wide_line_polygon_points_signed(x0, y0, x1, y1, width) else {
            plot(canvas, x0, y0, color, image_width, image_height, false);
            continue;
        };
        let mut masked = MaskedCanvas {
            canvas,
            mask: &mask,
        };
        scanline_polygon_fill(
            &mut masked,
            &stroke_points,
            color,
            image_width,
            image_height,
            false,
        )?;
    }
    Ok(())
}
