//! Pixel-type projections exposed by `DynamicImage` convenience methods.
//!
//! Pillow-facing operations use mode-owned strategies rather than these
//! generic carrier projections.

use super::{luma16_to_u8, DynamicImage};
use crate::raster::buffer::{GrayAlphaImage, GrayImage, ImageBuffer, RgbImage, RgbaImage};
use crate::raster::color::{Luma, LumaA, Rgb, Rgba};
use crate::raster::traits::GenericImageView;

impl DynamicImage {
    /// Returns a copy of this image as an RGB image.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[must_use]
    pub fn to_rgb8(&self) -> RgbImage {
        match self {
            DynamicImage::ImageRgb8(x) => x.clone(),
            DynamicImage::ImageI16(image)
            | DynamicImage::ImageI16L(image)
            | DynamicImage::ImageI16B(image)
            | DynamicImage::ImageI16N(image) => {
                // Pillow's I;16-to-byte conversions clip integer samples to
                // the byte range; they do not normalize 0..65535 to 0..255.
                let (width, height) = image.dimensions();
                RgbImage::from_fn(width, height, |x, y| {
                    let sample = luma16_to_u8(image.get_pixel(x, y)[0]);
                    Rgb([sample, sample, sample])
                })
            }
            _x => self.to_generic::<Rgb<u8>>(),
        }
    }

    /// Returns a copy of this image as an RGBA image.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[must_use]
    pub fn to_rgba8(&self) -> RgbaImage {
        match self {
            DynamicImage::ImageRgba8(x) => x.clone(),
            DynamicImage::ImageI16(image)
            | DynamicImage::ImageI16L(image)
            | DynamicImage::ImageI16B(image)
            | DynamicImage::ImageI16N(image) => {
                let (width, height) = image.dimensions();
                RgbaImage::from_fn(width, height, |x, y| {
                    let sample = luma16_to_u8(image.get_pixel(x, y)[0]);
                    Rgba([sample, sample, sample, u8::MAX])
                })
            }
            _x => self.to_generic::<Rgba<u8>>(),
        }
    }

    /// Returns a copy of this image as a Luma image.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[must_use]
    pub fn to_luma8(&self) -> GrayImage {
        match self {
            DynamicImage::One(x) | DynamicImage::ImageLuma8(x) | DynamicImage::ImagePalette8(x) => {
                x.clone()
            }
            DynamicImage::ImageI16(image)
            | DynamicImage::ImageI16L(image)
            | DynamicImage::ImageI16B(image)
            | DynamicImage::ImageI16N(image) => {
                let (width, height) = image.dimensions();
                GrayImage::from_fn(width, height, |x, y| {
                    Luma([luma16_to_u8(image.get_pixel(x, y)[0])])
                })
            }
            _x => self.to_generic::<Luma<u8>>(),
        }
    }

    /// Returns a copy of this image as a LumaA image.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[must_use]
    pub fn to_luma_alpha8(&self) -> GrayAlphaImage {
        match self {
            DynamicImage::ImageLumaA8(x)
            | DynamicImage::ImageLaPremultiplied8(x)
            | DynamicImage::ImagePaletteAlpha8(x) => x.clone(),
            DynamicImage::ImageI16(image)
            | DynamicImage::ImageI16L(image)
            | DynamicImage::ImageI16B(image)
            | DynamicImage::ImageI16N(image) => {
                let (width, height) = image.dimensions();
                GrayAlphaImage::from_fn(width, height, |x, y| {
                    LumaA([luma16_to_u8(image.get_pixel(x, y)[0]), u8::MAX])
                })
            }
            _x => self.to_generic::<LumaA<u8>>(),
        }
    }

    /// Returns a copy of this image as a Luma image (16-bit).
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[must_use]
    pub fn to_luma16(&self) -> ImageBuffer<Luma<u16>, Vec<u16>> {
        match self {
            DynamicImage::ImageI16(x)
            | DynamicImage::ImageI16L(x)
            | DynamicImage::ImageI16B(x)
            | DynamicImage::ImageI16N(x) => x.clone(),
            _x => self.to_generic::<Luma<u16>>(),
        }
    }
}
