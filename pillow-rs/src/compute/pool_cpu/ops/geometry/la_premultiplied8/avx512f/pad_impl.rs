//! AVX-512F Pad adapter for ImageLaPremultiplied8.

use crate::compute::pool_cpu::ops::geometry::helpers::pad_avx512f;
use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::PadFrame;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, Mode};

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &GrayAlphaImage,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<(GrayAlphaImage, u64, u64), PilError> {
    pad_avx512f::pad(
        image,
        frame,
        super::super::default::pad_impl::fill(frame.color),
        Mode::ImageLaPremultiplied8,
        selection,
    )
}
