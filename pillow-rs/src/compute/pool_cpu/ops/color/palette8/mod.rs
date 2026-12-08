//! Exact P-mode strategies for palette remapping and conversion.

pub(crate) mod default;
pub(crate) mod neon;
pub(crate) mod ops;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod ssse3;
pub(crate) mod wasm_simd128;

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;
pub(crate) mod convert;
