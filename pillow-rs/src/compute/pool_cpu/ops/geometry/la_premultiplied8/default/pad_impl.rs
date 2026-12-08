//! Native-sample default Pad kernel for ImageLaPremultiplied8.

use crate::compute::pool_cpu::ops::geometry::helpers::{
    pad_dimensions::PadFrame, pad_samples as samples,
};
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) const fn fill(color: Option<(u8, u8, u8, u8)>) -> [u8; 4] {
    match color {
        Some(color) => [color.0, color.3, color.0, color.0],
        None => [0, 0, 0, 0],
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn pad(image: &GrayAlphaImage, frame: PadFrame) -> Result<GrayAlphaImage, PilError> {
    samples::pad(image, frame, fill(frame.color))
}
