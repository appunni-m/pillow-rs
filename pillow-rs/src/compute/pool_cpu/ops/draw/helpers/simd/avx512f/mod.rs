//! AVX-512F span kernels shared by exact-mode Draw strategies.

mod span;

pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) use span::draw_span;
