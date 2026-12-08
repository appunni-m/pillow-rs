//! Native-sample default Pad kernel for One.

use crate::compute::pool_cpu::ops::geometry::helpers::{
    pad_dimensions::PadFrame, pad_samples as samples,
};
use crate::error::PilError;
use crate::raster::GrayImage;

// Pillow 13.0 `_imaging.c::getink` clips one-band UINT8 fill to one byte and
// `ImagingFill` repeats it; Mode::One must retain that byte, not threshold it.
// Sources: https://github.com/python-pillow/Pillow/blob/13.0.0/src/_imaging.c#L595-L611
// and https://github.com/python-pillow/Pillow/blob/13.0.0/src/libImaging/Fill.c#L54-L72.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) const fn fill(color: Option<(u8, u8, u8, u8)>) -> [u8; 4] {
    match color {
        Some(color) => [color.0, 0, 0, 0],
        None => [0, 0, 0, 0],
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn pad(image: &GrayImage, frame: PadFrame) -> Result<GrayImage, PilError> {
    samples::pad(image, frame, fill(frame.color))
}
