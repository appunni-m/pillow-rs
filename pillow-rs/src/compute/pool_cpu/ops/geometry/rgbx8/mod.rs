//! Exact-mode Pad strategy.

pub(crate) mod avx512f;
pub(crate) mod default;
pub(crate) mod helpers;
pub(crate) mod neon;
pub(crate) mod ops;
pub(crate) mod sse2;
pub(crate) mod wasm_simd128;
