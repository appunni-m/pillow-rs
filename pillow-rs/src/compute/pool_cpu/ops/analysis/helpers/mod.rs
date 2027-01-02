//! Shared mechanics for direct analysis operations.

pub(crate) mod bbox;
pub(crate) mod bbox_architecture;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod bbox_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod bbox_byte_pixels_avx512f;
pub(crate) mod bbox_execution;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod bbox_f32_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod bbox_u16_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod bbox_u16_packed_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod bbox_u8_pair_avx512f;
pub(crate) mod entropy_strategy;
pub(crate) mod extrema;
pub(crate) mod extrema_bytes;
pub(crate) mod extrema_bytes_execution;
pub(crate) mod extrema_execution;
pub(crate) mod get_channel_support;
pub(crate) mod get_data;
pub(crate) mod get_data_support;
pub(crate) mod getcolors;
pub(crate) mod getcolors_execution;
pub(crate) mod getcolors_support;
pub(crate) mod histogram_execution;
pub(crate) mod histogram_samples;
pub(crate) mod l16_samples;
pub(crate) mod logical_storage;
pub(crate) mod pixel_access;
pub(crate) mod projection;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod projection_avx512f;
pub(crate) mod projection_support;
pub(crate) mod projection_vector;
pub(crate) mod split_support;
pub(crate) mod stat;
pub(crate) mod stat_execution;
