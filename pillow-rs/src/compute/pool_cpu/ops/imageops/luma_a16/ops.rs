use crate::compute::pool_cpu::ops::imageops::helpers::strategy::{
    declare_invert_typed_avx512_mode, declare_quantize_native_mode,
};

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>;

// NO_PILLOW_SUPPORT: direct Rust Invert complements every native LA16 sample.
declare_invert_typed_avx512_mode!(
    ImageLumaA16,
    Input,
    4,
    2,
    "native high-depth Invert is a core-only mode extension",
);

// NO_PILLOW_SUPPORT: Pillow quantizes only L, P, RGB, and RGBA; this adds
// native LA16 color/alpha reduction as a Rust-only strategy.
declare_quantize_native_mode!(u16, "ImageLumaA16", ImageLumaA16);

// NO_PILLOW_SUPPORT: this native mode extends ImageOps CropBorder beyond Pillow modes.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const CROP_BORDER_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::imageops::helpers::strategy::crop_border_serial_support(
        crate::raster::Mode::ImageLumaA16,
        super::super::ops::CROP_BORDER_INPUTS,
    );
