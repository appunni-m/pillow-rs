//! I32 scalar helpers shared by architecture strategies.

mod scalar;

pub(super) use scalar::filter_i32_3x3_scalar;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(super) use scalar::filter_i32_5x5_scalar;
