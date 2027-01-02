//! Exact palette_alpha8 Transform projective policy for avx2.
use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_nearest_arch;

byte_mode_nearest_arch!(crate::raster::GrayAlphaImage, true);
