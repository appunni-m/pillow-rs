//! Original byte-prefix algorithm specialized for source `ImageRgb8`.

use super::super::super::helpers::put_data::{self as helpers, DataInput, PayloadLayout};
use crate::error::PilError;
use crate::raster::DynamicImage;

pub(crate) type Input = crate::raster::RgbImage;
pub(crate) type Kernel<'a> = DataInput<'a, crate::raster::Rgb<u8>>;

/// Applies a complete packed-pixel prefix to uniquely owned RGB storage.
// VERIFY: source=reviewed@2027-01-02/owned-packed-rgb; parity=pass@native-arm64-packed-rgb; benchmark=fail@native-arm64-public-call
pub(crate) fn execute_in_place(
    image: &mut Input,
    data: &[u8],
    lanes: &[u8],
) -> Result<bool, PilError> {
    if data.len().checked_div(3) != Some(lanes.len()) || !data.len().is_multiple_of(3) {
        return Ok(false);
    }
    let expected = (image.width() as usize)
        .checked_mul(image.height() as usize)
        .and_then(|count| count.checked_mul(3))
        .ok_or_else(|| PilError::DimensionError("putdata byte count overflow".into()))?;
    if data.len() > expected || image.as_raw().len() != expected {
        return Ok(false);
    }
    let original_lanes = if data.len() == expected {
        None
    } else {
        image
            .hidden_pixel_lanes()
            .map(|lanes| lanes.try_clone())
            .transpose()?
    };
    helpers::apply_hidden_lanes(image, original_lanes, data.len(), lanes, 1, |_| {
        [u8::MAX, 0]
    })?;
    image.write_validated_samples_preserving_hidden_lanes(0..data.len(), data);
    Ok(true)
}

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
        PayloadLayout::Rgb => helpers::native(image, data).map(DynamicImage::ImageRgb8),
        PayloadLayout::Color3 => helpers::native(image, data).map(DynamicImage::ImageRgb8),
        PayloadLayout::Rgba | PayloadLayout::Raw4 => {
            helpers::converted(width, height, data, || image.try_convert())
                .map(DynamicImage::ImageRgba8)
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
    super::super::super::helpers::put_data_value_at::write_compact_bytes(
        image,
        pixel_index,
        bytes,
        3,
        1,
        hidden_lanes,
        "putdata RGB storage mismatch",
        "putdata RGB hidden lane was missing",
        |_| [u8::MAX, 0],
        |_| [u8::MAX, 0],
    )
}
