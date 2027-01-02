//! Exact ycbcr8 Transform coordinate policy for avx2.
use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_arch;

byte_mode_vector_arch!(crate::raster::RgbImage, false, true);
