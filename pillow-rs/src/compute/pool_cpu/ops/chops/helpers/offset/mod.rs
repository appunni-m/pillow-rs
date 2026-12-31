//! Shared typed Offset kernels used by exact-mode strategies.

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod avx512f;
mod byte;
mod default;
mod luma16;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) use avx512f::{
    execute_bytes as execute_bytes_avx512f, execute_i16 as execute_i16_avx512f,
    execute_samples as execute_samples_avx512f,
};
pub(crate) use byte::execute_bytes;
pub(crate) use default::offset_pixels;
pub(crate) use luma16::execute_luma16;
