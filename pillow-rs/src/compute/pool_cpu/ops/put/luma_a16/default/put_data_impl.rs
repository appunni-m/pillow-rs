//! Original byte-prefix algorithm specialized for source `ImageLumaA16`.

use super::super::super::helpers::put_data::{self as helpers, DataInput, PayloadLayout};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>;
pub(crate) type Kernel<'a> = DataInput<'a, crate::raster::LumaA<u16>>;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
#[inline]
pub(crate) fn prepare<'a>(input: &'a Input, data: &'a [u8], payload: PayloadLayout) -> Kernel<'a> {
    DataInput {
        image: input,
        data,
        payload,
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
#[inline]
pub(crate) fn execute(input: Kernel<'_>) -> Result<DynamicImage, PilError> {
    let image = input.image;
    let data = input.data;
    let (width, height) = image.dimensions();
    match input.payload {
        PayloadLayout::Luma | PayloadLayout::Index => {
            helpers::converted(width, height, data, || image.try_convert())
                .map(DynamicImage::ImageLuma8)
        }
        PayloadLayout::LumaAlpha | PayloadLayout::IndexAlpha => {
            helpers::converted(width, height, data, || image.try_convert())
                .map(DynamicImage::ImageLumaA8)
        }
        PayloadLayout::Rgb | PayloadLayout::Color3 => {
            helpers::converted(width, height, data, || image.try_convert())
                .map(DynamicImage::ImageRgb8)
        }
        PayloadLayout::Rgba | PayloadLayout::Raw4 => {
            helpers::converted(width, height, data, || image.try_convert())
                .map(DynamicImage::ImageRgba8)
        }
    }
}
