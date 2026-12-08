//! Convert strategies for native 8-bit luma-alpha input.

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;
pub(crate) mod default;
pub(crate) mod helpers;
pub(crate) mod neon;
pub(crate) mod ops;
pub(crate) mod sse2;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub(crate) mod wasm_simd128;
