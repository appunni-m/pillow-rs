use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageRgbx8,
    crate::raster::RgbaImage,
    4,
    false,
    "transform ImageRgbx8 output shape mismatch"
);
