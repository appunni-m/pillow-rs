//! Native L-sample to RGB-output Point LUT kernel for the Default architecture.

use crate::compute::pool_cpu::ops::eval::helpers::point_rgb;
use crate::error::PilError;
use crate::raster::{GrayImage, RgbImage};

/// Applies the three channel-major output tables directly to each L sample.
// VERIFY: source=reviewed@2027-01-01/point-review; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<RgbImage, PilError> {
    point_rgb::execute(input, lut)
}
