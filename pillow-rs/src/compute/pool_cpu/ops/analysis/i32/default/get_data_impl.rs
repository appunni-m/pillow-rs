use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::logical_storage;
use crate::error::PilError;
use crate::image::ScalarImageSamples;
use crate::raster::{Mode, RgbaImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn get_data(image: &RgbaImage) -> Result<Vec<u8>, PilError> {
    logical_storage::copy_logical_byte_storage(image, Mode::ImageI32)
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

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn scalar_samples(image: &RgbaImage) -> Result<ScalarImageSamples, PilError> {
    let logical_bytes = logical_storage::logical_byte_storage(image, Mode::ImageI32)?;
    let values = helpers::try_collect_exact(
        logical_bytes
            .chunks_exact(4)
            .map(|sample| i32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]])),
    )?;
    Ok(ScalarImageSamples::Integer(values))
}
