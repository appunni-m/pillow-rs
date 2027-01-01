pub(crate) mod rgba;

pub(crate) mod gather;
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) mod neon;
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
pub(crate) mod sse2;
#[cfg(any(
    target_arch = "x86_64",
    all(target_arch = "x86", target_feature = "ssse3")
))]
pub(crate) mod ssse3;
pub(crate) mod wide;
