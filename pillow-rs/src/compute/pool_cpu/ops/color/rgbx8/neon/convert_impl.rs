//! Direct RGBX targets selected by the NEON architecture context.

use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

#[allow(
    unsafe_code,
    reason = "the selected NEON strategy establishes the feature precondition"
)]
// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, target: Mode) -> Result<DynamicImage, PilError> {
    match target {
        Mode::ImageLuma8 => luma8(source),
        Mode::ImageRgb8 => {
            // SAFETY: this route is selected only for the NEON strategy.
            match unsafe { super::super::super::rgba8::neon::convert_impl::execute_rgb(source) } {
                Ok(output) => Ok(DynamicImage::ImageRgb8(output)),
                Err(PilError::MemoryError(_)) => {
                    super::super::helpers::vector::execute(source, target)
                }
                Err(error) => Err(error),
            }
        }
        _ => super::super::helpers::vector::execute(source, target),
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn luma8(source: &RgbaImage) -> Result<DynamicImage, PilError> {
    let kernel =
        crate::compute::pool_cpu::ops::grayscale::rgbx8::default::grayscale_impl::prepare(source)?;
    let output =
        crate::compute::pool_cpu::ops::grayscale::rgbx8::neon::grayscale_impl::execute(kernel);
    let output = crate::compute::pool_cpu::ops::grayscale::helpers::luma::vector_output(
        source.width(),
        source.height(),
        output,
        "vector",
    )?;
    Ok(DynamicImage::ImageLuma8(output))
}
