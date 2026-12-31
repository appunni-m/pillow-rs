use crate::compute::pool_cpu::ops::transform::helpers::byte_mode_vector_avx512f;

byte_mode_vector_avx512f!(
    ImagePaletteAlpha8,
    crate::raster::GrayAlphaImage,
    2,
    false,
    "transform ImagePaletteAlpha8 output shape mismatch"
);
