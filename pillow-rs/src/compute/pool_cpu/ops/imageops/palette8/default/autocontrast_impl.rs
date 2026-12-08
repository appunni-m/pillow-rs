//! Default Autocontrast strategy over native palette indices.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// NO_PILLOW_SUPPORT: this transforms P indices directly and retains P identity.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: &GrayImage, lut: &[u8]) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if lut.len() != 256 {
        return Err(PilError::InternalError(
            "P Autocontrast lookup table must contain 256 entries".into(),
        ));
    }
    let identity_lut =
        crate::compute::pool_cpu::ops::imageops::helpers::histogram::lut_is_identity(lut, 1);
    if width == 0 || height == 0 || identity_lut {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImagePalette8(input.try_clone_owned()?));
    }
    let pixel_bytes = crate::checked_dims::CheckedDims::new(width, height, 1)?.total_bytes();
    let mut output = input.try_clone_owned()?;
    if output.as_raw().len() < pixel_bytes {
        return Err(PilError::InternalError(
            "P Autocontrast buffer shorter than image dimensions".into(),
        ));
    }
    for sample in &mut output.as_mut()[..pixel_bytes] {
        *sample = lut[usize::from(*sample)];
    }
    crate::compute::record_pipeline_operation_scalar_tail(pixel_bytes as u64);
    crate::compute::record_pipeline_operation_path("scalar-lut");
    Ok(DynamicImage::ImagePalette8(output))
}
