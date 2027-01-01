//! Serial rgb32f crop, retaining the original native sample algorithm.

use crate::compute::registry::support::InputContract;
use crate::error::PilError;
use crate::raster::{DynamicImage, Rgb, Rgb32FImage};

use super::super::super::helpers::crop::{CropRegion, SampleCrop};

pub(crate) const INPUTS: &[InputContract] = &[];

pub(crate) type Input = Rgb32FImage;
pub(crate) type Crop<'a> = SampleCrop<'a, Rgb<f32>>;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(image: &'a Input, region: CropRegion) -> Crop<'a> {
    SampleCrop::new(image, region)
}

// VERIFY: source=reviewed@2026-12-09; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(crop: Crop<'_>) -> Result<DynamicImage, PilError> {
    crop.execute().map(DynamicImage::ImageRgb32F)
}
