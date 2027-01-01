//! Native single-byte sample to three-band Point lookup.

use crate::error::PilError;
use crate::raster::{GrayImage, RgbImage};

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<RgbImage, PilError> {
    let output_len = input.as_raw().len().checked_mul(3).ok_or_else(|| {
        PilError::InternalError("Point gray-to-RGB output size overflowed".into())
    })?;
    if lut.len() != 3 * 256 {
        return Err(PilError::InternalError(
            "invalid Point gray-to-RGB LUT".into(),
        ));
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(output_len)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for &sample in input.as_raw() {
        let index = usize::from(sample);
        output.extend_from_slice(&[lut[index], lut[256 + index], lut[512 + index]]);
    }
    RgbImage::from_raw(input.width(), input.height(), output)
        .ok_or_else(|| PilError::InternalError("invalid Point gray-to-RGB dimensions".into()))
}
