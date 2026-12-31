//! Scalar Color3DLut kernel binding for `ImageCmyk8` source mode.

use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbaImage,
    size: (u32, u32, u32),
    table: &[f64],
    channels: u32,
    target_mode: Mode,
) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::lut::apply_native_rgba_samples(
        image,
        size,
        table,
        channels,
        target_mode,
    )
}
