use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::logical_storage;
use crate::error::PilError;
use crate::raster::{Mode, RgbImage};

// TODO(pillow-rs#3ptb): Rerun LAB GetData and GetDataBand with stored channel
// values, including zero-width, partial, and band-selected reads.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Copies the stored LAB pixel channels returned by Pillow's `Image.getdata`.
pub(crate) fn get_data(image: &RgbImage) -> Result<Vec<u8>, PilError> {
    logical_storage::copy_logical_byte_storage(image, Mode::ImageLab8)
}

// TODO(pillow-rs#3ptb): Rerun LAB GetDataBand parity with stored A/B channel
// values, including short output slices.
// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn write_band(image: &RgbImage, band: usize, output: &mut [u8]) -> Result<(), PilError> {
    helpers::write_interleaved_band(image.as_raw(), 3, band, output);
    Ok(())
}
