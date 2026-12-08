//! Exact I-mode AVX-512F transpose adapter.

mod transpose_impl;
pub(crate) use transpose_impl::execute;
