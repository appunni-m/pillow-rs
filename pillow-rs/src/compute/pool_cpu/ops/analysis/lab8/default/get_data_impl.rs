use crate::compute::pool_cpu::ops::analysis::helpers::get_data as helpers;
use crate::error::PilError;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
// TODO(pillow-rs#3ptb): make full-mode GetData expose logical unsigned LAB
// A/B values consistently with GetPixel and the explicit band path. Python's
// Image.getdata iterator materializes this raw result, while indexed reads use
// GetPixel's LAB bias conversion; freeze both access forms after correction.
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
