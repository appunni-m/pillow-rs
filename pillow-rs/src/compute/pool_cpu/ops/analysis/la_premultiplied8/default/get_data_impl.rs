use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::logical_storage;
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, Mode};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn get_data(image: &GrayAlphaImage) -> Result<Vec<u8>, PilError> {
    logical_storage::copy_logical_byte_storage(image, Mode::ImageLaPremultiplied8)
}

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn write_band(
    image: &GrayAlphaImage,
    band: usize,
    output: &mut [u8],
) -> Result<(), PilError> {
    helpers::write_interleaved_band(image.as_raw(), 2, band, output);
    Ok(())
}
