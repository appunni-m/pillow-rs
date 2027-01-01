//! Original byte-prefix algorithm specialized for source `ImageRgbPremultiplied8`.

use super::super::super::helpers::put_data::{self as helpers, DataInput, PayloadLayout};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::RgbaImage;
pub(crate) type Kernel<'a> = DataInput<'a, crate::raster::Rgba<u8>>;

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
        PayloadLayout::Rgba => {
            helpers::native(image, data).map(DynamicImage::ImageRgbPremultiplied8)
        }
        PayloadLayout::Raw4 => {
            helpers::native(image, data).map(DynamicImage::ImageRgbPremultiplied8)
        }
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute_value_at(
    image: &mut Input,
    pixel_index: usize,
    bytes: &[u8],
    hidden_lanes: Option<[u8; 2]>,
) -> Result<(), PilError> {
    super::super::super::helpers::put_data_value_at::write_plain_bytes(
        image.as_mut(),
        pixel_index,
        bytes,
        4,
        hidden_lanes,
        "putdata RGBA storage mismatch",
    )
}
