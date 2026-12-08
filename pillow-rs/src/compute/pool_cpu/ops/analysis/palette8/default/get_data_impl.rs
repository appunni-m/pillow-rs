use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::logical_storage;
use crate::error::PilError;
use crate::raster::GrayImage;
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn get_data(image: &GrayImage) -> Result<Vec<u8>, PilError> {
    logical_storage::copy_logical_byte_storage(image, Mode::ImagePalette8)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn get_data_view(image: &GrayImage) -> Result<&[u8], PilError> {
    logical_storage::logical_byte_storage(image, Mode::ImagePalette8)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn palette_indices_view(
    indices: &[u8],
    width: u32,
    height: u32,
) -> Result<&[u8], PilError> {
    logical_storage::logical_byte_slice(indices, width, height, 1, Mode::ImagePalette8)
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
            Mode::ImagePalette8,
        )?);
        Ok(())
    } else {
        Err(helpers::mode_carrier_mismatch(Mode::ImagePalette8))
    }
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Keep an owned P image's zero-copy index plane on the Palette8 strategy.
pub(crate) fn write_palette_indices_band(
    indices: &[u8],
    width: u32,
    height: u32,
    band: usize,
    output: &mut [u8],
) -> Result<(), PilError> {
    if band == 0 {
        output.copy_from_slice(logical_storage::logical_byte_slice(
            indices,
            width,
            height,
            1,
            Mode::ImagePalette8,
        )?);
        Ok(())
    } else {
        Err(helpers::mode_carrier_mismatch(Mode::ImagePalette8))
    }
}
