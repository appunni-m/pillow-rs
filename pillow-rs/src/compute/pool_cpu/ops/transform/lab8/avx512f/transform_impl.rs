use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageLab8,
    crate::raster::RgbImage,
    3,
    false,
    "transform ImageLab8 output shape mismatch"
);
