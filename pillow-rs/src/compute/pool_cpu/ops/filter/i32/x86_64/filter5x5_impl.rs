//! x86_64 baseline sequence for I-mode Filter5x5.

use super::super::default::filter5x5_impl::execute_with_fma;
use super::super::helpers::X86SeparateMulAdd;
use crate::error::PilError;
use crate::raster::{DynamicImage, RgbaImage};

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter::i32) fn execute(
    image: &RgbaImage,
    kernel: &[f32; 25],
    scale: f32,
    offset: f32,
) -> Result<DynamicImage, PilError> {
    execute_with_fma(image, kernel, scale, offset, &X86SeparateMulAdd).map(|(image, _)| image)
}
