use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageHsv8,
    crate::raster::RgbImage,
    3,
    false,
    "transform ImageHsv8 output shape mismatch"
);
