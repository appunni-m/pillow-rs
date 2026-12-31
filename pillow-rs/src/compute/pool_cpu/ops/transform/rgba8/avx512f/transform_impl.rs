use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageRgba8,
    crate::raster::RgbaImage,
    4,
    true,
    "transform ImageRgba8 output shape mismatch"
);
