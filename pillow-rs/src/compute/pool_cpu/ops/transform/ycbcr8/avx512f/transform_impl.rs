use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageYCbCr8,
    crate::raster::RgbImage,
    3,
    false,
    "transform ImageYCbCr8 output shape mismatch"
);
