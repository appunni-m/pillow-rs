//! Exact i16n Transform coordinate policy for wasm_simd128.
use crate::compute::pool_cpu::ops::transform::helpers::luma16_mode_vector_arch;

luma16_mode_vector_arch!(false);
