use crate::compute::pool_cpu::ops::imageops::helpers::strategy::{
    declare_invert_typed_avx512_mode, declare_quantize_native_mode,
};

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::Rgba<u16>, Vec<u16>>;

// NO_PILLOW_SUPPORT: direct Rust Invert complements every native RGBA16 sample.
declare_invert_typed_avx512_mode!(
    ImageRgba16,
    Input,
    8,
    2,
    "native high-depth Invert is a core-only mode extension",
);

// NO_PILLOW_SUPPORT: Pillow quantizes only L, P, RGB, and RGBA; this adds
// native RGBA16 color/alpha reduction as a Rust-only strategy.
declare_quantize_native_mode!(u16, "ImageRgba16", ImageRgba16);

// NO_PILLOW_SUPPORT: this native mode extends ImageOps CropBorder beyond Pillow modes.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const CROP_BORDER_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::imageops::helpers::strategy::crop_border_serial_support(
        crate::raster::Mode::ImageRgba16,
        super::super::ops::CROP_BORDER_INPUTS,
    );
