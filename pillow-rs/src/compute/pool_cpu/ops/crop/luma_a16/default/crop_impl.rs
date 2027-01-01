//! Serial luma_a16 crop, retaining the original native sample algorithm.

use crate::compute::registry::support::InputContract;
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, LumaA};

use super::super::super::helpers::crop::{CropRegion, SampleCrop};

pub(crate) const INPUTS: &[InputContract] = &[];

pub(crate) type Input = ImageBuffer<LumaA<u16>, Vec<u16>>;
pub(crate) type Crop<'a> = SampleCrop<'a, LumaA<u16>>;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(image: &'a Input, region: CropRegion) -> Crop<'a> {
    SampleCrop::new(image, region)
}

// VERIFY: source=reviewed@2026-12-09; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(crop: Crop<'_>) -> Result<DynamicImage, PilError> {
    crop.execute().map(DynamicImage::ImageLumaA16)
}
