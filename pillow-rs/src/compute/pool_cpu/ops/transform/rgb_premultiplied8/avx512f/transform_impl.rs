use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    4,
    false,
    "transform ImageRgbPremultiplied8 output shape mismatch"
);
