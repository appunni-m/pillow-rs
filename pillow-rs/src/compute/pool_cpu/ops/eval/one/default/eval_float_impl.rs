//! Native One sample lookup into Pillow's floating output mode.

use crate::compute::pool_cpu::ops::eval::helpers::point_float;
use crate::error::PilError;
use crate::raster::{GrayImage, RgbaImage};

// VERIFY: source=pending; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[f64]) -> Result<RgbaImage, PilError> {
    point_float::execute(input, lut)
}
