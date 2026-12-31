//! Explicit AVX-512F arithmetic shared by byte, I32, and F32 Transform modes.

pub(crate) use affine_bilinear::{Avx512FKernel, checked_kernel};

mod affine_bilinear;
