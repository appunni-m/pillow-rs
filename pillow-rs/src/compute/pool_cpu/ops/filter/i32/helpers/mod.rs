//! I32 arithmetic and scalar helpers shared by mode strategies.

mod arithmetic;
mod scalar;
mod uniform_image;

pub(super) use arithmetic::{
    F32MulAdd, X86SeparateMulAdd, uniform_i32_filter5x5_is_identity_with_arithmetic,
};
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(super) use scalar::filter_i32_5x5_scalar;
pub(super) use scalar::{clip_i32_filter, filter_i32_3x3_scalar};
pub(super) use uniform_image::uniform_i32_filter3x3_is_identity;
