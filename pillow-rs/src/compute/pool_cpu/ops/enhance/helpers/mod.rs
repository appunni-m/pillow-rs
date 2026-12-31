//! Shared native-sample helpers used by exact-mode enhancement strategies.
pub(crate) mod color_saturation;
pub(crate) mod contrast;
pub(crate) mod contrast_route;
pub(crate) mod contrast_vector;
pub(crate) mod native;
pub(crate) mod sharpness;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod sharpness_avx512f;
pub(crate) mod sharpness_vector;
pub(crate) mod strategy;
pub(crate) mod vector;
