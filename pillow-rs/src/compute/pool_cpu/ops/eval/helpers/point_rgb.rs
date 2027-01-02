//! Native single-byte sample to three-band Point lookup.

use crate::error::PilError;
use crate::raster::{GrayImage, RgbImage};

const PACKED_TABLE_MINIMUM_PIXELS: usize = 4096;

// VERIFY: source=reviewed@2027-01-02/point-rgb-packed; parity=pass@2027-01-02/native-arm64-point; benchmark=pass@2027-01-02/point-rgb-default
fn map_packed(source: &[u8], lut: &[u8], output: &mut [u8]) {
    let table: [[u8; 3]; 256] =
        std::array::from_fn(|index| [lut[index], lut[256 + index], lut[512 + index]]);
    for (destination, &sample) in output.chunks_exact_mut(3).zip(source) {
        destination.copy_from_slice(&table[usize::from(sample)]);
    }
}

// VERIFY: source=reviewed@2027-01-02/point-rgb-packed; parity=pass@2027-01-02/native-arm64-point; benchmark=pass@2027-01-02/point-rgb-default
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
    if input.as_raw().len() >= PACKED_TABLE_MINIMUM_PIXELS {
        output.resize(output_len, 0);
        map_packed(input.as_raw(), lut, &mut output);
    } else {
        for &sample in input.as_raw() {
            let index = usize::from(sample);
            output.extend_from_slice(&[lut[index], lut[256 + index], lut[512 + index]]);
        }
    }
    RgbImage::from_raw(input.width(), input.height(), output)
        .ok_or_else(|| PilError::InternalError("invalid Point gray-to-RGB dimensions".into()))
}
