//! Pillow's zero/nonzero bilevel expansion for alpha insertion.

use super::super::super::helpers::{
    alpha_mask::{MaskStrategy, normalize_sample},
    put_alpha::set_default_alpha_output_hidden_lanes,
};
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, GrayImage, Mode};

// Pillow 13.0 `Convert.c::bit2rgb` maps every nonzero `1` sample to 255 before
// PutAlpha writes the new alpha band. Direct Rust carriers may contain values
// Pillow cannot represent; this extension follows the same zero/nonzero rule.
// NO_PILLOW_SUPPORT: noncanonical samples in direct Rust `One` carriers have
// no equivalent Pillow image input.
// TODO(pillow-rs#3ptb): add target-only expected outputs for noncanonical One
// destination samples in constant-alpha and image-mask PutAlpha routes.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn constant(image: &GrayImage, alpha: u8) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    for (destination, source) in output.pixels_mut().zip(image.pixels()) {
        destination[0] = bilevel_luma(source[0]);
        destination[1] = alpha;
    }
    set_default_alpha_output_hidden_lanes(&mut output, Mode::ImageLumaA8)?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn mask(image: &GrayImage, mask: MaskStrategy<'_>) -> Result<GrayAlphaImage, PilError> {
    mask.with_samples(
        |samples| masked_samples::<true>(image, samples),
        |samples| masked_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn masked_samples<const MASK_ONE: bool>(
    image: &GrayImage,
    mask: &[u8],
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    for ((destination, source), alpha) in output
        .pixels_mut()
        .zip(image.pixels())
        .zip(mask.iter().copied())
    {
        destination[0] = bilevel_luma(source[0]);
        destination[1] = normalize_sample::<MASK_ONE>(alpha);
    }
    set_default_alpha_output_hidden_lanes(&mut output, Mode::ImageLumaA8)?;
    Ok(output)
}

#[inline(always)]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn bilevel_luma(sample: u8) -> u8 {
    if sample == 0 { 0 } else { u8::MAX }
}
