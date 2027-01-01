//! Shared support for exact-mode grayscale strategies.

pub(crate) mod luma;

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
pub(crate) mod x86_luma;

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) mod neon_luma;

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub(crate) mod wasm_luma;
