//! AVX-512F Pad adapter for ImageRgba16.

use crate::compute::pool_cpu::ops::geometry::helpers::pad_avx512f;
use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::PadFrame;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &crate::raster::ImageBuffer<crate::raster::Rgba<u16>, Vec<u16>>,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<
    (
        crate::raster::ImageBuffer<crate::raster::Rgba<u16>, Vec<u16>>,
        u64,
        u64,
    ),
    PilError,
> {
    pad_avx512f::pad(
        image,
        frame,
        super::super::default::pad_impl::fill(frame),
        Mode::ImageRgba16,
        selection,
    )
}
