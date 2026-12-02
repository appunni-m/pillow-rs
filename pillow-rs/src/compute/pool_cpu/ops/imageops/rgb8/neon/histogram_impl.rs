//! NEON-selected RGB histogram LUT kernels.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-03; parity=pass@direct-imageops-boundaries-current-develop-20261203; benchmark=pending
pub(crate) fn autocontrast(input: &RgbImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::histogram::apply_rgb_autocontrast_architecture(
        input, lut,
    )
}

// VERIFY: source=reviewed@2026-12-03; parity=pass@direct-imageops-boundaries-current-develop-20261203; benchmark=pending
pub(crate) fn equalize(input: &RgbImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::histogram::apply_rgb_equalize_architecture(
        input, lut,
    )
}
