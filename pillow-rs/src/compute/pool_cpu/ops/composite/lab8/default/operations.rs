//! Serial native-sample implementations for ImageLab8.

use crate::compute::pool_cpu::ops::composite::ops::CompositeLayout;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};
use std::sync::Arc;

const MODE: Mode = Mode::ImageLab8;

// VERIFY: source=reviewed@2027-01-02/lab-direct-merge; parity=pass@lab-direct-merge-20270102-arm64; benchmark=pending
pub(crate) fn merge(
    source: &GrayImage,
    remaining: &[Arc<DynamicImage>],
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::composite::helpers::merge::interleave(
        source,
        remaining,
        MODE,
        crate::compute::pool_cpu::ops::composite::ops::MergeLayout::Three,
    )
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn composite(
    source: &DynamicImage,
    destination: &DynamicImage,
    mask: &DynamicImage,
    mask_alpha: bool,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::composite::helpers::composite::execute(
        source,
        destination,
        mask,
        mask_alpha,
        MODE,
        CompositeLayout::Byte { channels: 3 },
    )
}
