//! Native L-sample to RGB-output Point LUT kernel for the Default architecture.

use crate::error::PilError;
use crate::raster::{GrayImage, RgbImage};

/// Applies the three channel-major output tables directly to each L sample.
// VERIFY: source=reviewed@2026-11-29; parity=pass@cpu-full-default-current-develop-20261129-batch-03-retry-01; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<RgbImage, PilError> {
    let output_len =
        input.as_raw().len().checked_mul(3).ok_or_else(|| {
            PilError::InternalError("Point L-to-RGB output size overflowed".into())
        })?;
    if lut.len() != 3 * 256 {
        return Err(PilError::InternalError(
            "Point L-to-RGB kernel received an invalid LUT".into(),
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
        .ok_or_else(|| PilError::InternalError("Point L-to-RGB dimensions were invalid".into()))
}
