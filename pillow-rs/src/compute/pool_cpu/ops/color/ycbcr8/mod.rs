//! YCbCr8 source-mode conversion strategies.

pub(crate) mod default;
pub(crate) mod ops;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f;
