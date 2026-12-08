//! AArch64 NEON strategy for filtered signed-32 sample Resize.

pub(crate) mod plan;
pub(crate) mod resize_impl;
mod resize_kernels;

pub(super) use plan::LANES;
