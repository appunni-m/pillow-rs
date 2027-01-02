#[cfg(target_arch = "aarch64")]
pub(crate) mod aarch64;
pub(crate) mod avx;
pub(crate) mod avx2;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f;
pub(crate) mod default;
pub(crate) mod helpers;
pub(crate) mod neon;
pub(crate) mod ops;
pub(crate) mod sse2;
#[cfg(target_arch = "wasm32")]
pub(crate) mod wasm32;
pub(crate) mod wasm_simd128;
#[cfg(target_arch = "x86")]
pub(crate) mod x86;
#[cfg(target_arch = "x86_64")]
pub(crate) mod x86_64;
