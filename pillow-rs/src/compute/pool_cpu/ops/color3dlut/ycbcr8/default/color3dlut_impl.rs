//! Scalar native-sample Color3DLut for `ImageYCbCr8`.

use crate::compute::pool_cpu::ops::color3dlut::helpers::lut;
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
    lut::apply_native_rgb_samples(image, size, table, channels, target_mode)
}
