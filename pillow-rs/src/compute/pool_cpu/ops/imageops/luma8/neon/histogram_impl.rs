//! NEON-selected L histogram LUT kernels.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-03; parity=pass@direct-imageops-boundaries-current-develop-20261203; benchmark=pending
pub(crate) fn autocontrast(input: &GrayImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::histogram::apply_luma_autocontrast_architecture(
        input, lut,
    )
}

// VERIFY: source=reviewed@2026-12-03; parity=pass@direct-imageops-boundaries-current-develop-20261203; benchmark=pending
pub(crate) fn equalize(input: &GrayImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::histogram::apply_luma_equalize_architecture(
        input, lut,
    )
}
