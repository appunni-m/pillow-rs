use crate::compute::pool_cpu::ops::imageops::helpers::strategy::{
    declare_invert_typed_avx512_mode, declare_quantize_native_mode,
};

pub(crate) type Input = crate::raster::Rgba32FImage;

// NO_PILLOW_SUPPORT: direct Rust Invert applies `1.0 - sample` to every RGBA32F sample.
declare_invert_typed_avx512_mode!(
    ImageRgba32F,
    Input,
    16,
    4,
    "native high-depth Invert is a core-only mode extension",
);

// NO_PILLOW_SUPPORT: Pillow quantizes only L, P, RGB, and RGBA; this adds
// native RGBA32F color/alpha reduction as a Rust-only strategy.
declare_quantize_native_mode!(f32, "ImageRgba32F", ImageRgba32F);

// NO_PILLOW_SUPPORT: this native mode extends ImageOps CropBorder beyond Pillow modes.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const CROP_BORDER_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::imageops::helpers::strategy::crop_border_serial_support(
        crate::raster::Mode::ImageRgba32F,
        super::super::ops::CROP_BORDER_INPUTS,
    );
