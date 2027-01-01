//! Wasm SIMD128-selected native YCbCr Color3DLut kernel.

use crate::compute::pool_cpu::ops::color3dlut::helpers::lut_vector;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbImage,
    size: (u32, u32, u32),
    table: &[f64],
    channels: u32,
    target_mode: Mode,
) -> Result<DynamicImage, PilError> {
    lut_vector::apply_rgb_samples(image, size, table, channels, target_mode)
}
