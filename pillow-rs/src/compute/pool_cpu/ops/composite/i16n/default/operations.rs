//! Serial native-sample implementations for ImageI16N.

use crate::compute::pool_cpu::ops::composite::ops::CompositeLayout;
use crate::error::PilError;
use crate::raster::{DynamicImage, Luma16Image, Mode};
use std::sync::Arc;

const MODE: Mode = Mode::ImageI16N;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn merge(
    source: &Luma16Image,
    remaining: &[Arc<DynamicImage>],
) -> Result<DynamicImage, PilError> {
    if !remaining.is_empty() {
        return Err(PilError::InternalError(
            "identity Merge received extra bands".into(),
        ));
    }
    source.try_clone_owned().map(DynamicImage::ImageI16N)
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
        CompositeLayout::U16 { channels: 1 },
    )
}
