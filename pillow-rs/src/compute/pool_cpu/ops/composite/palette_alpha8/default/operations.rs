//! Serial native-sample implementations for ImagePaletteAlpha8.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};
use std::sync::Arc;

const MODE: Mode = Mode::ImagePaletteAlpha8;

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn merge(
    source: &GrayImage,
    remaining: &[Arc<DynamicImage>],
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::composite::helpers::merge::interleave(
        source,
        remaining,
        MODE,
        crate::compute::pool_cpu::ops::composite::ops::MergeLayout::Two,
    )
}
