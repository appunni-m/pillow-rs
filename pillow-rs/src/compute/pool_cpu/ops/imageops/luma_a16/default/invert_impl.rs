//! Native ImageLumaA16 sample inversion for the Default strategy.

use crate::error::PilError;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn execute(input: &super::super::ops::Input) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    let samples = crate::compute::pool_cpu::ops::imageops::helpers::pixel::invert_typed_samples(
        input.as_raw(),
        width,
        height,
        4,
        |sample| u16::MAX - sample,
    )?;
    let output = super::super::ops::Input::from_raw(width, height, samples)
        .ok_or_else(|| PilError::InternalError("invert LA16 buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageLumaA16(output))
}
