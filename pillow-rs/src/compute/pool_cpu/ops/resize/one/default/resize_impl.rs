//! Direct one-byte sampling for Pillow's bilevel Resize mode.

use crate::error::PilError;
use crate::pipeline::ResampleFilter;
use crate::raster::GrayImage;

// VERIFY: source=reviewed@2027-01-01/one-nearest-sample-copy; parity=pending; benchmark=pending
pub(crate) fn from_nearest_bytes(
    bytes: Vec<u8>,
    width: u32,
    height: u32,
) -> Result<GrayImage, PilError> {
    GrayImage::from_raw(width, height, bytes).ok_or_else(|| {
        PilError::ValueError("one-byte Resize failed to create its output plane".into())
    })
}

// VERIFY: source=reviewed@2026-11-15; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &GrayImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
) -> Result<GrayImage, PilError> {
    let bytes = super::super::super::helpers::byte_samples::resize::<1>(
        input.as_raw(),
        input.dimensions(),
        (width, height),
        filter,
        bounds,
    )?;
    GrayImage::from_raw(width, height, bytes).ok_or_else(|| {
        PilError::ValueError("one-byte Resize failed to create its output plane".into())
    })
}
