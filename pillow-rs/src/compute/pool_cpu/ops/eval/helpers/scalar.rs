//! Shared native u16 sample mapping for the four exact Pillow I;16 identities.

use crate::error::PilError;
use crate::raster::{ImageBuffer, Luma};

pub(crate) type U16LumaImage = ImageBuffer<Luma<u16>, Vec<u16>>;

/// Narrows the signed intermediate used by Pillow's native I;16 point transform.
// VERIFY: source=reviewed@2027-01-01/point-u16-narrow; parity=pending; benchmark=n/a
pub(crate) fn point_u16_sample(value: f64) -> u16 {
    (value as i32) as u16
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub(crate) fn map_u16<F>(image: &mut U16LumaImage, mut map: F) -> Result<(), PilError>
where
    F: FnMut(u16) -> Result<u16, PilError>,
{
    for pixel in image.pixels_mut() {
        pixel.0[0] = map(pixel.0[0])?;
    }
    Ok(())
}
