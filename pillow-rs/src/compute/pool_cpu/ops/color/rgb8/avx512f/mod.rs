//! AVX-512F Convert strategies for RGB input.

pub(crate) mod convert_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod four_byte_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod hsv_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod luma_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod luma_alpha_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod i16_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod numeric_impl;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod rgb24;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod ycbcr_impl;
