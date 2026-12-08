use crate::error::PilError;
use crate::raster::GrayImage;

/// Runs P's serial remap strategy through the shared native-byte kernel.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(source: &GrayImage, destination: &[u8]) -> Result<Vec<u8>, PilError> {
    super::super::super::helpers::remap_palette::scalar(source.as_raw(), destination)
}
