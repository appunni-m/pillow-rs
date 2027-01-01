//! Native-sample default Pad kernel for ImagePalette8.

use crate::compute::pool_cpu::ops::geometry::helpers::{
    pad_dimensions::PadFrame, pad_samples as samples,
};
use crate::error::PilError;
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) const fn fill(color: Option<(u8, u8, u8, u8)>) -> [u8; 4] {
    match color {
        Some(color) => [color.0, 0, 0, 0],
        None => [0, 0, 0, 0],
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn pad(image: &GrayImage, frame: PadFrame) -> Result<GrayImage, PilError> {
    samples::pad(image, frame, fill(frame.color))
}
