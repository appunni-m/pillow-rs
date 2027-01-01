//! Default serial LA AlphaComposite kernel.

use crate::compute::pool_cpu::ops::composite::helpers::alpha_composite;
use crate::error::PilError;
use crate::raster::GrayAlphaImage;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayAlphaImage,
    destination: &GrayAlphaImage,
) -> Result<GrayAlphaImage, PilError> {
    let (width, height) = destination.dimensions();
    let output =
        alpha_composite::apply::<2>(source.as_raw(), destination.as_raw(), width, height, "LA")?;
    GrayAlphaImage::from_raw(width, height, output)
        .ok_or_else(|| PilError::InternalError("LA AlphaComposite output shape mismatch".into()))
}
