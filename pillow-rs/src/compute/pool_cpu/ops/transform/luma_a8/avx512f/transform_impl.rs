use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageLumaA8,
    crate::raster::GrayAlphaImage,
    2,
    true,
    "transform ImageLumaA8 output shape mismatch"
);
