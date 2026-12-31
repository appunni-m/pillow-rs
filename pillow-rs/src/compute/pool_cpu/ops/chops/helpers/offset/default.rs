//! Shared typed Default kernels for exact-mode Offset strategies.

use crate::error::PilError;
use crate::raster::buffer::ImageBuffer;
use crate::raster::traits::Pixel;

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
/// Wrap typed pixels by Pillow's ordinary pixel-coordinate Offset rule.
pub(crate) fn offset_pixels<P>(
    image: &ImageBuffer<P, Vec<P::Subpixel>>,
    xoffset: i32,
    yoffset: i32,
) -> Result<ImageBuffer<P, Vec<P::Subpixel>>, PilError>
where
    P: Pixel,
{
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return ImageBuffer::try_new(width, height);
    }

    let source_x = (-(i64::from(xoffset))).rem_euclid(i64::from(width)) as u32;
    let source_y = (-(i64::from(yoffset))).rem_euclid(i64::from(height)) as u32;
    let mut output = ImageBuffer::try_new(width, height)?;
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let source_x = ((u64::from(x) + u64::from(source_x)) % u64::from(width)) as u32;
        let source_y = ((u64::from(y) + u64::from(source_y)) % u64::from(height)) as u32;
        *pixel = *image.get_pixel(source_x, source_y);
    }
    let width_usize = width as usize;
    let height_usize = height as usize;
    let xshift = source_x as usize;
    let yshift = source_y as usize;
    if !output.remap_hidden_pixel_lanes_from(image, |index| {
        let output_x = index % width_usize;
        let output_y = index / width_usize;
        let source_x = ((output_x as u64 + xshift as u64) % width_usize as u64) as usize;
        let source_y = ((output_y as u64 + yshift as u64) % height_usize as u64) as usize;
        source_y * width_usize + source_x
    })? {
        return Err(PilError::InternalError(
            "Offset hidden pixel mapping did not match the output extent".into(),
        ));
    }
    Ok(output)
}
