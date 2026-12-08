//! Exact L-mode strategies for palette remapping and conversion.

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;
pub(crate) mod default;
pub(crate) mod neon;
pub(crate) mod ops;
pub(crate) mod sse2;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod ssse3;
pub(crate) mod wasm_simd128;

pub(crate) mod helpers;

pub(crate) mod convert;
