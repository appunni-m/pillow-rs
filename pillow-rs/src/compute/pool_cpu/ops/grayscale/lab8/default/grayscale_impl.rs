//! Serial grayscale strategy for Pillow's LAB mode.

use super::super::super::helpers::luma::{Checked, finish};
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{GrayImage, Rgb, RgbImage};

pub(crate) type Input = RgbImage;
pub(crate) type Kernel<'a> = Checked<'a, Rgb<u8>>;

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn prepare(input: &Input) -> Result<Kernel<'_>, PilError> {
    Checked::new(input)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(input: Kernel<'_>) -> Result<GrayImage, PilError> {
    // Stream the shared LAB-to-sRGB transform directly into luma, so the
    // Rust-only LAB grayscale extension does not materialize an RGB raster.
    let samples =
        crate::compute::pool_cpu::ops::color::helpers::lab_to_srgb::srgb_pixels(input.input)?;
    let mut bytes = try_buffer_with_capacity(input.dimensions.total_bytes())?;
    for [red, green, blue] in samples {
        bytes.push(crate::color::grayscale_rgb_pixel(
            &[red, green, blue],
            32768,
        ));
    }
    finish(input.input.width(), input.input.height(), bytes)
}
