//! Default f32 ImageChops strategy.

use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

use super::super::super::ops::ChopsRequest;

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
// Scope: preserve the exact F32 carrier through shared Default Chops dispatch.
pub(crate) fn execute(image: &RgbaImage, request: ChopsRequest) -> Result<DynamicImage, PilError> {
    super::super::super::helpers::default::execute_typed(image, request, DynamicImage::ImageF32)
}
