//! Native I;16B sample transforms for the Default architecture.

use crate::compute::pool_cpu::ops::eval::helpers::scalar::{self, U16LumaImage};
use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-01/point-u16-narrow; parity=pending; benchmark=pending
pub(crate) fn affine(image: &mut U16LumaImage, scale: f64, offset: f64) -> Result<(), PilError> {
    scalar::map_u16(image, |value| {
        Ok(scalar::point_u16_sample(f64::from(value) * scale + offset))
    })
}

// VERIFY: source=reviewed@2027-01-01/point-u16-narrow; parity=pending; benchmark=pending
pub(crate) fn callable<F>(image: &mut U16LumaImage, callback: &mut F) -> Result<(), PilError>
where
    F: FnMut(f64) -> Result<f64, PilError>,
{
    scalar::map_u16(image, |value| {
        callback(f64::from(value)).map(scalar::point_u16_sample)
    })
}
