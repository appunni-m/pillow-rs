//! Convert strategies for Pillow's 32-bit float mode.

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;
pub(crate) mod default;
pub(crate) mod ops;
