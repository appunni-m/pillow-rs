use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute(image: &GrayImage, size: u32) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::filter::helpers::mode_filter::execute::<_, 1>(image, size)
        .map(DynamicImage::ImagePalette8)
}
