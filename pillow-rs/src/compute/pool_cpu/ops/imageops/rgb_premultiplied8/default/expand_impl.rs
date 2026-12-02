//! Native ImageRgbPremultiplied8 samples for ImageOps.expand's Default strategy.
use crate::raster::RgbaImage;

use crate::error::PilError;

pub(super) type Input = RgbaImage;

pub(crate) struct Kernel<'a> {
    input: &'a Input,
    border: crate::pipeline::ExpandMargins,
    fill: [u8; 4],
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn prepare(
    input: &Input,
    border: crate::pipeline::ExpandMargins,
    fill: (u8, u8, u8, u8),
) -> Kernel<'_> {
    Kernel {
        input,
        border,
        fill: [fill.0, fill.1, fill.2, fill.3],
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn execute(kernel: Kernel<'_>) -> Result<Input, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::expand::expand_buffer(
        kernel.input,
        kernel.border,
        4,
        4,
        &kernel.fill,
    )
}
