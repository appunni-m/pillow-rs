//! Pillow-compatible resize semantics and coefficient helpers.
//!
//! The family facade preserves the existing crate paths while keeping the
//! sampling, coefficient, pass, mode, and execution responsibilities in
//! focused child modules.
// TODO(pillow-rs#3ptb): restore parallel Resize scheduling in the dedicated
// `pool_parallel` owner; this shared compatibility path stays serial.

mod alpha;

mod coefficients;
pub(crate) mod filters;
mod float;
mod horizontal_passes;

mod luma16;

mod samples;
mod vertical_passes;

pub(crate) use alpha::unpremultiply_channel;

#[cfg(feature = "gpu")]
pub(crate) use coefficients::try_vec_with_capacity;
pub(crate) use coefficients::{
    FilterCoeffs, FilterCoeffsF64, compact_resize_coeffs_to_source_span, fixed_point_to_u8,
    try_precompute_coeffs, try_precompute_coeffs_boxed_for_filter, try_precompute_coeffs_f64,
    try_precompute_coeffs_f64_boxed_with_kernel,
};
pub(crate) use filters::filter_from_resample;
#[cfg(target_arch = "x86_64")]
pub(crate) use float::X86FmaToken;
pub(crate) use float::{
    F64MulAdd, PortableFma, PortableSeparateMulAdd, f_resize_coefficients_allow_finite_fma,
    f_resize_samples_allow_finite_fma,
};
pub(crate) use horizontal_passes::horizontal_pass_rgb_row;
#[cfg(feature = "gpu")]
pub(crate) use luma16::luma16_resample_big_endian;

pub(crate) use samples::{try_f32_samples_from_le_bytes, try_i32_samples_from_le_bytes};
pub(crate) use vertical_passes::vertical_pass_rgb_row;
