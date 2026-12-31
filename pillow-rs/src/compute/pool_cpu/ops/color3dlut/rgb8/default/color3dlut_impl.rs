//! Scalar Color3DLut kernel binding for `ImageRgb8` source mode.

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
    super::super::super::helpers::lut::apply_native_rgb_samples(
        image,
        size,
        table,
        channels,
        target_mode,
    )
}
