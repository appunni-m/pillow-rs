//! Checked dimensions shared by native RGB8 expansion strategies.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn dimensions(source: &RgbImage) -> Result<(usize, usize), PilError> {
    let input = CheckedDims::new_allow_empty(source.width(), source.height(), 3)?;
    let output = CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    if source.as_raw().len() != input.total_bytes() {
        return Err(unsupported());
    }
    Ok((input.total_pixels(), output.total_bytes()))
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn unsupported() -> PilError {
    PilError::NotImplementedError(
        "SIMD Convert is unsupported for the validated image layout/parameters".into(),
    )
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
#[cfg(target_arch = "aarch64")]
pub(crate) fn execute(source: &RgbImage) -> Result<crate::raster::RgbaImage, PilError> {
    let (_, bytes) = dimensions(source)?;
    let mut output =
        crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity(bytes)?;
    for pixel in source.as_raw().chunks_exact(3) {
        output.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    crate::compute::record_pipeline_operation_path("scalar-control");
    crate::raster::RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGBA Convert output shape mismatch".into()))
}
