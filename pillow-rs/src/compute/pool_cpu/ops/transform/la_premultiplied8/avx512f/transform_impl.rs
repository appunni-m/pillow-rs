use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageLaPremultiplied8,
    crate::raster::GrayAlphaImage,
    2,
    false,
    "transform ImageLaPremultiplied8 output shape mismatch"
);
