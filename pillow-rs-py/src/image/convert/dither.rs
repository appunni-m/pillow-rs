//! Host-visible dither consumption when Pillow retries a conversion via its base mode.

use pillow_rs::Mode;
use pillow_rs::Mode::{
    ImageCmyk8, ImageF32, ImageHsv8, ImageI16, ImageI16B, ImageI16L, ImageI16N, ImageI32,
    ImageLaPremultiplied8, ImageLuma8, ImageLumaA8, ImagePalette8, ImagePaletteAlpha8, ImageRgb8,
    ImageRgbPremultiplied8, ImageRgba8, ImageRgbx8, ImageYCbCr8, One,
};

// Pillow's public wrapper can call ImagingCore.convert twice with the same
// Python dither object. These pairs identify the first native conversion's
// rejection followed by a successful base conversion. They do not select
// the Rust pixel algorithm.
// VERIFY: source=reviewed@2027-01-01/convert-dither-retry; parity=pending; benchmark=n/a
pub(super) fn retries(source: Mode, target: Mode, dither: &pillow_rs::DitherInput) -> bool {
    if target == One
        && matches!(source, ImageRgba8 | ImageRgbx8)
        && matches!(
            dither,
            pillow_rs::DitherInput::SignedInteger(0) | pillow_rs::DitherInput::Integer(0)
        )
    {
        return false;
    }
    let wide = matches!(target, ImageI16 | ImageI16L | ImageI16B | ImageI16N);
    let scalar = matches!(target, ImageI32 | ImageF32);
    let palette = matches!(target, ImagePalette8 | ImagePaletteAlpha8);
    match source {
        One => matches!(target, ImageLaPremultiplied8 | ImageRgbPremultiplied8) || palette || wide,
        ImageLumaA8 => matches!(target, One | ImageRgbPremultiplied8) || palette || scalar || wide,
        ImagePaletteAlpha8 => {
            matches!(target, ImageLaPremultiplied8 | ImageRgbPremultiplied8) || wide
        }
        ImageRgba8 => matches!(target, One | ImageLaPremultiplied8) || wide,
        ImageRgbPremultiplied8 | ImageRgbx8 | ImageCmyk8 | ImageYCbCr8 | ImageHsv8 => {
            color_retries(source, target)
        }
        ImageI32 => {
            matches!(
                target,
                One | ImageLumaA8
                    | ImageLaPremultiplied8
                    | ImageRgbPremultiplied8
                    | ImageCmyk8
                    | ImageYCbCr8
            ) || palette
        }
        ImageF32 => {
            matches!(
                target,
                One | ImageLumaA8
                    | ImageLaPremultiplied8
                    | ImageRgb8
                    | ImageRgba8
                    | ImageRgbPremultiplied8
                    | ImageRgbx8
                    | ImageCmyk8
                    | ImageYCbCr8
                    | ImageHsv8
            ) || palette
                || wide
        }
        ImageI16 | ImageI16L | ImageI16B | ImageI16N => wide_retries(source, target),
        _ => false,
    }
}

// VERIFY: source=reviewed@2027-01-01/convert-dither-color; parity=pending; benchmark=n/a
fn color_retries(source: Mode, target: Mode) -> bool {
    let wide = matches!(target, ImageI16 | ImageI16L | ImageI16B | ImageI16N);
    let scalar = matches!(target, ImageI32 | ImageF32);
    let palette = matches!(target, ImagePalette8 | ImagePaletteAlpha8);
    match source {
        ImageRgbPremultiplied8 => {
            matches!(
                target,
                One | ImageLuma8
                    | ImageLumaA8
                    | ImageLaPremultiplied8
                    | ImageRgbx8
                    | ImageCmyk8
                    | ImageYCbCr8
                    | ImageHsv8
            ) || scalar
                || wide
        }
        ImageRgbx8 => {
            matches!(
                target,
                One | ImageLaPremultiplied8 | ImageRgba8 | ImageRgbPremultiplied8
            ) || wide
        }
        ImageCmyk8 => {
            matches!(
                target,
                One | ImageLuma8
                    | ImageLumaA8
                    | ImageLaPremultiplied8
                    | ImageRgbPremultiplied8
                    | ImageYCbCr8
            ) || palette
                || scalar
                || wide
        }
        ImageYCbCr8 => {
            matches!(
                target,
                One | ImageLaPremultiplied8
                    | ImageRgba8
                    | ImageRgbPremultiplied8
                    | ImageRgbx8
                    | ImageCmyk8
                    | ImageHsv8
            ) || palette
                || scalar
                || wide
        }
        ImageHsv8 => {
            matches!(
                target,
                One | ImageLuma8
                    | ImageLumaA8
                    | ImageLaPremultiplied8
                    | ImageRgba8
                    | ImageRgbPremultiplied8
                    | ImageRgbx8
                    | ImageCmyk8
                    | ImageYCbCr8
            ) || palette
                || scalar
                || wide
        }
        _ => false,
    }
}

// VERIFY: source=reviewed@2027-01-01/convert-dither-wide; parity=pending; benchmark=n/a
fn wide_retries(source: Mode, target: Mode) -> bool {
    let wide = matches!(target, ImageI16 | ImageI16L | ImageI16B | ImageI16N);
    let palette = matches!(target, ImagePalette8 | ImagePaletteAlpha8);
    match source {
        ImageI16 | ImageI16L | ImageI16B | ImageI16N => {
            let rgb_retry = match target {
                ImageRgb8 => source != ImageI16,
                ImageRgba8 => true,
                _ => false,
            };
            matches!(
                target,
                One | ImageLumaA8
                    | ImageLaPremultiplied8
                    | ImageRgbPremultiplied8
                    | ImageRgbx8
                    | ImageCmyk8
                    | ImageYCbCr8
                    | ImageHsv8
            ) || palette
                || (wide && source != target)
                || rgb_retry
        }
        _ => false,
    }
}
