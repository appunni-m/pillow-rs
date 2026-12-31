//! Native Rgba32FImage samples for ImageOps.expand's Default strategy.
use crate::raster::Rgba32FImage;

use crate::error::PilError;
use crate::pipeline::NativeColorInput;

pub(super) type Input = Rgba32FImage;

pub(crate) struct Kernel<'a> {
    input: &'a Input,
    border: crate::pipeline::ExpandMargins,
    fill: [f32; 4],
}

// NO_PILLOW_SUPPORT: native RGBA32F expansion defaults its absent alpha to 1.0.
// VERIFY: source=reviewed@2026-12-16; parity=pass@6dae7414c919418fb6bd25cd28205826; benchmark=n/a
pub(super) fn prepare(
    input: &Input,
    border: crate::pipeline::ExpandMargins,
    fill: (u8, u8, u8, u8),
    native_fill: Option<NativeColorInput>,
) -> Kernel<'_> {
    let fill = match native_fill {
        Some(input) => [
            input.float_component(0, 0.0) as f32,
            input.float_component(1, 0.0) as f32,
            input.float_component(2, 0.0) as f32,
            input.float_component(3, 1.0) as f32,
        ],
        None => [
            f32::from(fill.0),
            f32::from(fill.1),
            f32::from(fill.2),
            f32::from(fill.3),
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
        16,
        4,
        &kernel.fill,
    )
}
