use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::compute::pool_cpu::ops::analysis::helpers::logical_storage;
use crate::error::PilError;
use crate::raster::{Mode, RgbImage};

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Converts logical LAB carrier pixels into Pillow's unsigned mode bytes.
pub(crate) fn get_data(image: &RgbImage) -> Result<Vec<u8>, PilError> {
    let mut output = logical_storage::copy_logical_byte_storage(image, Mode::ImageLab8)?;
    for pixel in output.chunks_exact_mut(3) {
        pixel[1] = pixel[1].wrapping_add(128);
        pixel[2] = pixel[2].wrapping_add(128);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-03; parity=pass@migration-parity-5edff8802d3a4f77b0188cec96e38125; benchmark=pending
pub(crate) fn write_band(image: &RgbImage, band: usize, output: &mut [u8]) -> Result<(), PilError> {
    helpers::write_interleaved_band(image.as_raw(), 3, band, output);
    if band == 1 || band == 2 {
        // The raster stores LAB a/b centered; Pillow exposes unsigned mode bytes.
        for sample in output {
            *sample = sample.wrapping_add(128);
        }
    }
    Ok(())
}
