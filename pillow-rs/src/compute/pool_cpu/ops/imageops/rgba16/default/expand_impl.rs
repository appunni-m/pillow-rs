//! Native ImageRgba16 samples for ImageOps.expand's Default strategy.
use crate::raster::{ImageBuffer, Rgba};

use crate::error::PilError;
use crate::pipeline::NativeColorInput;

pub(super) type Input = ImageBuffer<Rgba<u16>, Vec<u16>>;

pub(crate) struct Kernel<'a> {
    input: &'a Input,
    border: crate::pipeline::ExpandMargins,
    fill: [u16; 4],
}

// NO_PILLOW_SUPPORT: native RGBA16 expansion clamps channels and defaults alpha opaque.
// VERIFY: source=reviewed@2026-12-16; parity=pass@6dae7414c919418fb6bd25cd28205826; benchmark=n/a
pub(super) fn prepare(
    input: &Input,
    border: crate::pipeline::ExpandMargins,
    fill: (u8, u8, u8, u8),
    native_fill: Option<NativeColorInput>,
) -> Kernel<'_> {
    let fill = match native_fill {
        Some(input) => [
            input.u16_component(0, 0),
            input.u16_component(1, 0),
            input.u16_component(2, 0),
            input.u16_component(3, u16::MAX),
        ],
        None => [
            u16::from(fill.0),
            u16::from(fill.1),
            u16::from(fill.2),
            u16::from(fill.3),
        ],
    };
    Kernel {
        input,
        border,
        fill,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(super) fn execute(kernel: Kernel<'_>) -> Result<Input, PilError> {
    crate::compute::pool_cpu::ops::imageops::helpers::expand::expand_buffer(
        kernel.input,
        kernel.border,
        8,
        4,
        &kernel.fill,
    )
}
