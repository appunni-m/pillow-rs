//! Serial native-sample implementations for ImagePalette8.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};
use std::sync::Arc;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn merge(
    source: &GrayImage,
    remaining: &[Arc<DynamicImage>],
) -> Result<DynamicImage, PilError> {
    if !remaining.is_empty() {
        return Err(PilError::InternalError(
            "identity Merge received extra bands".into(),
        ));
    }
    source.try_clone_owned().map(DynamicImage::ImagePalette8)
}
