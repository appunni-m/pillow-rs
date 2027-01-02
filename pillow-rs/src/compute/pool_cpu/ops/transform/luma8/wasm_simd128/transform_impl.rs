//! Exact luma8 Transform coordinate policy for wasm_simd128.
use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_arch;

byte_mode_vector_arch!(crate::raster::GrayImage, false, false);
