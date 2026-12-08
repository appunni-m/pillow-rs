//! Convert strategies for Pillow's signed 32-bit integer mode.

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;
pub(crate) mod default;
pub(crate) mod ops;
