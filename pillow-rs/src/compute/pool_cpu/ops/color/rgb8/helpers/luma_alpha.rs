//! Native RGB8 to LumaA8 output kernel shared by byte-RGB source modes.

use crate::error::PilError;
use crate::raster::{Mode, RgbImage};

// TODO(pillow-rs#3ptb): freeze RGB8-to-LA/La outputs and selection/fallback
// receipts; retain AVX-512F only if full-call timing beats the serial strategy.
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbImage) -> Result<(Vec<u8>, u64), PilError> {
    crate::compute::pool_cpu::ops::color::helpers::convert::native_rgb::to_luma_alpha_opaque::<
        3,
        false,
    >(
        source.as_raw(),
        source.width(),
        source.height(),
        Mode::ImageRgb8,
    )
}
