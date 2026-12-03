use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::error::PilError;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn get_data(image: &RgbImage) -> Result<Vec<u8>, PilError> {
    Ok(image.as_raw().clone())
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
