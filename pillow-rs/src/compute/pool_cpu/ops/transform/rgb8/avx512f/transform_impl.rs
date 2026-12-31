use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageRgb8,
    crate::raster::RgbImage,
    3,
    false,
    "transform ImageRgb8 output shape mismatch"
);
