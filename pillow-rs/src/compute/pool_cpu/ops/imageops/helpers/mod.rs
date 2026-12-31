//! Reusable imageops kernels and strategy declarations.

pub(crate) mod autocontrast;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod autocontrast_avx512f;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f_typed_invert;
pub(crate) mod colorize;
pub(crate) mod crop_border;
pub(crate) mod equalize;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod equalize_avx512f;
pub(crate) mod expand;
pub(crate) mod expand_edges;
pub(crate) mod expand_strategy;
pub(crate) mod expand_vector;
pub(crate) mod hidden_lanes;
pub(crate) mod histogram;
pub(crate) mod lut_strategy;
pub(crate) mod native_bytes;
pub(crate) mod pixel;
pub(crate) mod point_lut;
pub(crate) mod point_support;
pub(crate) mod quantize;
pub(crate) mod quantize_rgb_source;
pub(crate) mod strategy;
pub(crate) mod wrapper_routes;

pub(crate) use wrapper_routes::{
    IMAGEOPS_COLORIZE_CHILDREN, IMAGEOPS_COLORIZE_LUT_CHILDREN, IMAGEOPS_INVERT_CHILDREN,
    IMAGEOPS_LUT_CHILDREN,
};
