use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::logical_storage;
use crate::error::PilError;
use crate::raster::{GrayImage, Mode};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn get_data(image: &GrayImage) -> Result<Vec<u8>, PilError> {
    logical_storage::copy_logical_byte_storage(image, Mode::ImageLuma8)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn get_data_view(image: &GrayImage) -> Result<&[u8], PilError> {
    logical_storage::logical_byte_storage(image, Mode::ImageLuma8)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn write_band(
    image: &GrayImage,
    band: usize,
    output: &mut [u8],
) -> Result<(), PilError> {
    if band == 0 {
        output.copy_from_slice(logical_storage::logical_byte_storage(
            image,
            Mode::ImageLuma8,
        )?);
        Ok(())
    } else {
        Err(helpers::mode_carrier_mismatch(Mode::ImageLuma8))
    }
}
