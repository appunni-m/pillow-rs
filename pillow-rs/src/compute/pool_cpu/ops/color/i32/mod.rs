//! Convert strategies for Pillow's signed 32-bit integer mode.

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;
pub(crate) mod default;
#[cfg(all(
    target_arch = "aarch64",
    target_feature = "neon",
    target_endian = "little"
))]
pub(crate) mod neon;
pub(crate) mod ops;
