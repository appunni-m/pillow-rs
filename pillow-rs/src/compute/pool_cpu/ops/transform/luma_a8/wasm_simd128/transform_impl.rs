//! Exact luma_a8 Transform coordinate policy for wasm_simd128.
use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_arch;

byte_mode_vector_arch!(crate::raster::GrayAlphaImage, false, false);
