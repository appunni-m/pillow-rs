use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageLuma8,
    crate::raster::GrayImage,
    1,
    false,
    "transform ImageLuma8 output shape mismatch"
);
