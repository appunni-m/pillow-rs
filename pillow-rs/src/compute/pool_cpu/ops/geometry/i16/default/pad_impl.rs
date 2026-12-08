//! Native-sample default Pad kernel for ImageI16.

use crate::compute::pool_cpu::ops::geometry::helpers::{
    pad_dimensions::PadFrame, pad_samples as samples,
};
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn fill(frame: PadFrame) -> [u16; 4] {
    match frame.native_color {
        Some(input) => {
            // Pillow's I;16 `Image.new` fill stores the scalar's low 16 bits.
            // The cast wraps directly into this native sample representation.
            [input.component(0, 0) as u16; 4]
        }
        None => match frame.color {
            Some(color) => [color.0 as u16; 4],
            None => [0; 4],
        },
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn pad<P>(
    image: &ImageBuffer<P, Vec<u16>>,
    frame: PadFrame,
) -> Result<ImageBuffer<P, Vec<u16>>, PilError>
where
    P: Pixel<Subpixel = u16>,
{
    samples::pad(image, frame, fill(frame))
}
