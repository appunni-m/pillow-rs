use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::scalar_storage;
use crate::error::PilError;
use crate::image::ScalarImageSamples;
use crate::raster::{Mode, RgbaImage};

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn get_data(image: &RgbaImage) -> Result<Vec<u8>, PilError> {
    Ok(scalar_storage::logical_scalar_bytes(
        image.as_raw(),
        image.width(),
        image.height(),
        Mode::ImageF32,
    )?
    .to_vec())
}

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn write_band(
    image: &RgbaImage,
    _band: usize,
    output: &mut [u8],
) -> Result<(), PilError> {
    helpers::write_interleaved_band(image.as_raw(), 4, 0, output);
    Ok(())
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn scalar_samples(image: &RgbaImage) -> Result<ScalarImageSamples, PilError> {
    let logical_bytes = scalar_storage::logical_scalar_bytes(
        image.as_raw(),
        image.width(),
        image.height(),
        Mode::ImageF32,
    )?;
    let values = logical_bytes
        .chunks_exact(4)
        .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) as f64)
        .collect();
    Ok(ScalarImageSamples::Float(values))
}
