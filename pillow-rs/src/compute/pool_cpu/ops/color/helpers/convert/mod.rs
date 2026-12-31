//! Prepared planning and sample helpers shared by typed Convert strategies.

pub(crate) mod alpha;
pub(crate) mod binary;
pub(crate) mod four_byte_layout;
pub(crate) mod four_byte_to_luma_alpha;
pub(crate) mod high_depth;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod high_depth_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod hsv_avx512f;
pub(crate) mod lab_target;
pub(crate) mod luma16;
pub(crate) mod luma8;
pub(crate) mod matrix;
pub(crate) mod native_luma_channels;
pub(crate) mod native_luma_numeric;
pub(crate) mod native_rgb;
pub(crate) mod palette;
pub(crate) mod physical_lanes;
pub(crate) mod pixel;
pub(crate) mod premultiplied;
pub(crate) mod prepared;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod rgb24_pack_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod rgb_luma_avx512f;
pub(super) mod target_compositions;
pub(crate) mod transparent;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod ycbcr_avx512f;
pub(crate) use target_compositions::classify_target_composition;
pub(crate) mod wide;
