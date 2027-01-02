//! Exact luma8 Transform coordinate policy for neon.
use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_arch;

byte_mode_vector_arch!(crate::raster::GrayImage, true, false);
