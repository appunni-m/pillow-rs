//! Direct analysis and GetData support contracts with prepared CPU selection.
//! Analysis mode support is declared by exact-mode owners; this module aggregates
//! declarations and orchestrates prepared operations.

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationModeRoute, OperationSupport,
    PaletteKnowledge, RequestFacts, StrategyInputs, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) use super::helpers::bbox_execution::prepare as prepare_get_bbox;
pub(crate) use super::helpers::extrema_bytes_execution::prepare as prepare_get_extrema_bytes;
pub(crate) use super::helpers::extrema_execution::prepare as prepare_get_extrema;
pub(crate) use super::helpers::getcolors_execution::prepare_getcolors;
pub(crate) use super::helpers::stat_execution::prepare_stat;

const NO_INPUTS: &[InputContract] = &[];
const HISTOGRAM_MASK_MODES: &[Mode] = &[Mode::One, Mode::ImageLuma8];
// Pillow's masked Histogram/Entropy rejects I/F source images; their unmasked
// extrema routes remain separate.
const HISTOGRAM_MASK_SOURCE_MODES: &[Mode] = &[
    Mode::One,
    Mode::ImageLuma8,
    Mode::ImageLumaA8,
    Mode::ImageLaPremultiplied8,
    Mode::ImagePalette8,
    Mode::ImagePaletteAlpha8,
    Mode::ImageRgb8,
    Mode::ImageRgba8,
    Mode::ImageRgbPremultiplied8,
    Mode::ImageRgbx8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageLab8,
    Mode::ImageHsv8,
    Mode::ImageI16,
    Mode::ImageI16L,
    Mode::ImageI16B,
    Mode::ImageI16N,
    Mode::ImageLumaA16,
    Mode::ImageRgb16,
    Mode::ImageRgba16,
    Mode::ImageRgb32F,
    Mode::ImageRgba32F,
];
const HISTOGRAM_EXTREMA_MODES: &[Mode] = &[Mode::ImageI32, Mode::ImageF32];
const HISTOGRAM_MASK_INPUT: InputContract = InputContract::HistogramMask {
    source_modes: HISTOGRAM_MASK_SOURCE_MODES,
    source_rejection: "image has wrong mode",
    modes: HISTOGRAM_MASK_MODES,
    mode_rejection: "bad transparency mask",
    size_rejection: "images do not match",
};
pub(super) const ANALYSIS_MASK_INPUTS: &[InputContract] = &[HISTOGRAM_MASK_INPUT];
// NO_PILLOW_SUPPORT: Entropy's explicit I/F extrema input is a Rust API extension.
pub(super) const ENTROPY_INPUTS: &[InputContract] = &[
    HISTOGRAM_MASK_INPUT,
    InputContract::HistogramExtrema {
        modes: HISTOGRAM_EXTREMA_MODES,
    },
];
pub(super) const HISTOGRAM_INPUTS: &[InputContract] = &[
    HISTOGRAM_MASK_INPUT,
    InputContract::HistogramExtrema {
        modes: HISTOGRAM_EXTREMA_MODES,
    },
];

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_get_pixel_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::GET_PIXEL_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::GET_PIXEL_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::GET_PIXEL_SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::GET_PIXEL_SUPPORT,
        Mode::ImageI32 => super::i32::ops::GET_PIXEL_SUPPORT,
        Mode::ImageF32 => super::f32::ops::GET_PIXEL_SUPPORT,
        Mode::ImageI16 => super::i16::ops::GET_PIXEL_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::GET_PIXEL_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::GET_PIXEL_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::GET_PIXEL_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::GET_PIXEL_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::GET_PIXEL_SUPPORT,
    }
}

/// TODO(pillow-rs#3ptb): verify all 25 typed result shapes and Default receipts in CPU parity.
pub(crate) static GET_PIXEL_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::GetPixel, NO_INPUTS, classify_get_pixel_mode);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_get_pixel_rgba_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageI32 => super::i32::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageF32 => super::f32::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageI16 => super::i16::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::GET_PIXEL_RGBA_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::GET_PIXEL_RGBA_SUPPORT,
    }
}

/// TODO(pillow-rs#3ptb): verify fixed-RGBA8 extension output across all exact modes.
pub(crate) static GET_PIXEL_RGBA_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::GetPixelRgba,
    NO_INPUTS,
    classify_get_pixel_rgba_mode,
);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn classify_get_extrema_bytes_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageI32 => super::i32::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageF32 => super::f32::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageI16 => super::i16::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::GET_EXTREMA_BYTES_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::GET_EXTREMA_BYTES_SUPPORT,
    }
}

/// Exhaustive mode support for byte-valued Rust/JS compatibility extrema.
/// TODO(pillow-rs#3ptb): record target-only outputs for all 25 byte-result
/// modes (including I/F carrier-byte lanes, u16 clamp/scaling, LA16 projection,
/// RGB32F alpha, and empty inputs), plus Default fallback receipts for each
/// non-Default Architecture request.
pub(crate) static GET_EXTREMA_BYTES_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::GetExtremaBytes,
    NO_INPUTS,
    classify_get_extrema_bytes_mode,
);

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_histogram_entropy_mode_support(mode: Mode) -> (ModeSupport, ModeSupport) {
    match mode {
        Mode::One => super::one::ops::histogram_entropy_support(),
        Mode::ImageLuma8 => super::luma8::ops::histogram_entropy_support(),
        Mode::ImageLumaA8 => super::luma_a8::ops::histogram_entropy_support(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::histogram_entropy_support(),
        Mode::ImagePalette8 => super::palette8::ops::histogram_entropy_support(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::histogram_entropy_support(),
        Mode::ImageRgb8 => super::rgb8::ops::histogram_entropy_support(),
        Mode::ImageRgba8 => super::rgba8::ops::histogram_entropy_support(),
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::histogram_entropy_support(),
        Mode::ImageRgbx8 => super::rgbx8::ops::histogram_entropy_support(),
        Mode::ImageCmyk8 => super::cmyk8::ops::histogram_entropy_support(),
        Mode::ImageYCbCr8 => super::ycbcr8::ops::histogram_entropy_support(),
        Mode::ImageLab8 => super::lab8::ops::histogram_entropy_support(),
        Mode::ImageHsv8 => super::hsv8::ops::histogram_entropy_support(),
        Mode::ImageI32 => super::i32::ops::histogram_entropy_support(),
        Mode::ImageF32 => super::f32::ops::histogram_entropy_support(),
        Mode::ImageI16 => super::i16::ops::histogram_entropy_support(),
        Mode::ImageI16L => super::i16l::ops::histogram_entropy_support(),
        Mode::ImageI16B => super::i16b::ops::histogram_entropy_support(),
        Mode::ImageI16N => super::i16n::ops::histogram_entropy_support(),
        Mode::ImageLumaA16 => super::luma_a16::ops::histogram_entropy_support(),
        Mode::ImageRgb16 => super::rgb16::ops::histogram_entropy_support(),
        Mode::ImageRgba16 => super::rgba16::ops::histogram_entropy_support(),
        Mode::ImageRgb32F => super::rgb32f::ops::histogram_entropy_support(),
        Mode::ImageRgba32F => super::rgba32f::ops::histogram_entropy_support(),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_histogram_mode(mode: Mode) -> ModeSupport {
    classify_histogram_entropy_mode_support(mode).0
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_entropy_mode(mode: Mode) -> ModeSupport {
    classify_histogram_entropy_mode_support(mode).1
}

/// Exhaustive Histogram contract, including mask inputs and its per-mode
/// result band/bin layout.
pub(crate) static HISTOGRAM_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::Histogram,
    HISTOGRAM_INPUTS,
    classify_histogram_mode,
);

/// Exhaustive Entropy support; the implementation composes the Histogram child.
pub(crate) static ENTROPY_SUPPORT: OperationSupport = OperationSupport::composed(
    OperationId::Entropy,
    ENTROPY_INPUTS,
    classify_entropy_mode,
    &[OperationId::Histogram],
);

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_getcolors_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::GET_COLORS_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::GET_COLORS_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::GET_COLORS_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::GET_COLORS_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::GET_COLORS_SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::GET_COLORS_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::GET_COLORS_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::GET_COLORS_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::GET_COLORS_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::GET_COLORS_SUPPORT,
        Mode::ImageI32 => super::i32::ops::GET_COLORS_SUPPORT,
        Mode::ImageF32 => super::f32::ops::GET_COLORS_SUPPORT,
        Mode::ImageI16 => super::i16::ops::GET_COLORS_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::GET_COLORS_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::GET_COLORS_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::GET_COLORS_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::GET_COLORS_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::GET_COLORS_SUPPORT,
    }
}

/// Exhaustive GetColors mode contract, including Pillow's I;16 rejection.
/// TODO(pillow-rs#3ptb): freeze CPU parity and terminal-receipt cases for the
/// 25-mode × Architecture matrix before marking this operation complete.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) static GET_COLORS_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::GetColors, NO_INPUTS, classify_getcolors_mode);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_stat_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::stat_mode_support(),
        Mode::ImageLuma8 => super::luma8::ops::stat_mode_support(),
        Mode::ImageLumaA8 => super::luma_a8::ops::stat_mode_support(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::stat_mode_support(),
        Mode::ImagePalette8 => super::palette8::ops::stat_mode_support(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::stat_mode_support(),
        Mode::ImageRgb8 => super::rgb8::ops::stat_mode_support(),
        Mode::ImageRgba8 => super::rgba8::ops::stat_mode_support(),
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::stat_mode_support(),
        Mode::ImageRgbx8 => super::rgbx8::ops::stat_mode_support(),
        Mode::ImageCmyk8 => super::cmyk8::ops::stat_mode_support(),
        Mode::ImageYCbCr8 => super::ycbcr8::ops::stat_mode_support(),
        Mode::ImageLab8 => super::lab8::ops::stat_mode_support(),
        Mode::ImageHsv8 => super::hsv8::ops::stat_mode_support(),
        Mode::ImageI32 => super::i32::ops::stat_mode_support(),
        Mode::ImageF32 => super::f32::ops::stat_mode_support(),
        Mode::ImageI16 => super::i16::ops::stat_mode_support(),
        Mode::ImageI16L => super::i16l::ops::stat_mode_support(),
        Mode::ImageI16B => super::i16b::ops::stat_mode_support(),
        Mode::ImageI16N => super::i16n::ops::stat_mode_support(),
        Mode::ImageLumaA16 => super::luma_a16::ops::stat_mode_support(),
        Mode::ImageRgb16 => super::rgb16::ops::stat_mode_support(),
        Mode::ImageRgba16 => super::rgba16::ops::stat_mode_support(),
        Mode::ImageRgb32F => super::rgb32f::ops::stat_mode_support(),
        Mode::ImageRgba32F => super::rgba32f::ops::stat_mode_support(),
    }
}

/// Exhaustive Stat support; non-scalar modes compose the Histogram child.
/// `ImageStat.Stat` consumes its separate histogram-property reducer; the
/// feature-gated `_migration_direct_stat` route exercises this native strategy.
/// TODO(pillow-rs#3ptb): freeze and run target-only outputs for all modes and
/// architectures, including mask faults and selected/fallback receipts.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) static STAT_SUPPORT: OperationSupport = OperationSupport::composed(
    OperationId::Stat,
    ANALYSIS_MASK_INPUTS,
    classify_stat_mode,
    &[OperationId::Histogram],
);

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn classify_split_route(mode: Mode) -> OperationModeRoute {
    match mode {
        Mode::One => super::one::ops::split_mode_route(),
        Mode::ImageLuma8 => super::luma8::ops::split_mode_route(),
        Mode::ImageLumaA8 => super::luma_a8::ops::split_mode_route(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::split_mode_route(),
        Mode::ImagePalette8 => super::palette8::ops::split_mode_route(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::split_mode_route(),
        Mode::ImageRgb8 => super::rgb8::ops::split_mode_route(),
        Mode::ImageRgba8 => super::rgba8::ops::split_mode_route(),
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::split_mode_route(),
        Mode::ImageRgbx8 => super::rgbx8::ops::split_mode_route(),
        Mode::ImageCmyk8 => super::cmyk8::ops::split_mode_route(),
        Mode::ImageYCbCr8 => super::ycbcr8::ops::split_mode_route(),
        Mode::ImageLab8 => super::lab8::ops::split_mode_route(),
        Mode::ImageHsv8 => super::hsv8::ops::split_mode_route(),
        Mode::ImageI32 => super::i32::ops::split_mode_route(),
        Mode::ImageF32 => super::f32::ops::split_mode_route(),
        Mode::ImageI16 => super::i16::ops::split_mode_route(),
        Mode::ImageI16L => super::i16l::ops::split_mode_route(),
        Mode::ImageI16B => super::i16b::ops::split_mode_route(),
        Mode::ImageI16N => super::i16n::ops::split_mode_route(),
        Mode::ImageLumaA16 => super::luma_a16::ops::split_mode_route(),
        Mode::ImageRgb16 => super::rgb16::ops::split_mode_route(),
        Mode::ImageRgba16 => super::rgba16::ops::split_mode_route(),
        Mode::ImageRgb32F => super::rgb32f::ops::split_mode_route(),
        Mode::ImageRgba32F => super::rgba32f::ops::split_mode_route(),
    }
}

/// Exhaustive Split support; each mode exposes its exact copy or child route.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) static SPLIT_SUPPORT: OperationSupport = OperationSupport::routed(
    OperationId::Split,
    NO_INPUTS,
    classify_split_route,
    &[OperationId::ExtractBand],
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn classify_get_extrema_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageI32 => super::i32::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageF32 => super::f32::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageI16 => super::i16::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::GET_EXTREMA_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::GET_EXTREMA_SUPPORT,
    }
}

/// Exhaustive native-mode extrema support and architecture fallback contract.
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) static GET_EXTREMA_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::GetExtrema,
    NO_INPUTS,
    classify_get_extrema_mode,
);

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn classify_get_channel_route(mode: Mode) -> OperationModeRoute {
    match mode {
        Mode::One => super::one::ops::get_channel_mode_route(),
        Mode::ImageLuma8 => super::luma8::ops::get_channel_mode_route(),
        Mode::ImageLumaA8 => super::luma_a8::ops::get_channel_mode_route(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::get_channel_mode_route(),
        Mode::ImagePalette8 => super::palette8::ops::get_channel_mode_route(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::get_channel_mode_route(),
        Mode::ImageRgb8 => super::rgb8::ops::get_channel_mode_route(),
        Mode::ImageRgba8 => super::rgba8::ops::get_channel_mode_route(),
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::get_channel_mode_route(),
        Mode::ImageRgbx8 => super::rgbx8::ops::get_channel_mode_route(),
        Mode::ImageCmyk8 => super::cmyk8::ops::get_channel_mode_route(),
        Mode::ImageYCbCr8 => super::ycbcr8::ops::get_channel_mode_route(),
        Mode::ImageLab8 => super::lab8::ops::get_channel_mode_route(),
        Mode::ImageHsv8 => super::hsv8::ops::get_channel_mode_route(),
        Mode::ImageI32 => super::i32::ops::get_channel_mode_route(),
        Mode::ImageF32 => super::f32::ops::get_channel_mode_route(),
        Mode::ImageI16 => super::i16::ops::get_channel_mode_route(),
        Mode::ImageI16L => super::i16l::ops::get_channel_mode_route(),
        Mode::ImageI16B => super::i16b::ops::get_channel_mode_route(),
        Mode::ImageI16N => super::i16n::ops::get_channel_mode_route(),
        Mode::ImageLumaA16 => super::luma_a16::ops::get_channel_mode_route(),
        Mode::ImageRgb16 => super::rgb16::ops::get_channel_mode_route(),
        Mode::ImageRgba16 => super::rgba16::ops::get_channel_mode_route(),
        Mode::ImageRgb32F => super::rgb32f::ops::get_channel_mode_route(),
        Mode::ImageRgba32F => super::rgba32f::ops::get_channel_mode_route(),
    }
}

/// Exhaustive GetChannel contract aggregated from exact-mode owners.
/// TODO(pillow-rs#3ptb): verify all 25 mode outputs, wrapper routes, and
/// selected/fallback receipts in CPU parity.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) static GET_CHANNEL_SUPPORT: OperationSupport = OperationSupport::routed(
    OperationId::GetChannel,
    NO_INPUTS,
    classify_get_channel_route,
    &[OperationId::ExtractBand],
);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_get_data_support(mode: Mode) -> (ModeSupport, ModeSupport, ModeSupport) {
    match mode {
        Mode::One => super::one::ops::get_data_mode_support(),
        Mode::ImageLuma8 => super::luma8::ops::get_data_mode_support(),
        Mode::ImageLumaA8 => super::luma_a8::ops::get_data_mode_support(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::get_data_mode_support(),
        Mode::ImagePalette8 => super::palette8::ops::get_data_mode_support(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::get_data_mode_support(),
        Mode::ImageRgb8 => super::rgb8::ops::get_data_mode_support(),
        Mode::ImageRgba8 => super::rgba8::ops::get_data_mode_support(),
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::get_data_mode_support(),
        Mode::ImageRgbx8 => super::rgbx8::ops::get_data_mode_support(),
        Mode::ImageCmyk8 => super::cmyk8::ops::get_data_mode_support(),
        Mode::ImageYCbCr8 => super::ycbcr8::ops::get_data_mode_support(),
        Mode::ImageLab8 => super::lab8::ops::get_data_mode_support(),
        Mode::ImageHsv8 => super::hsv8::ops::get_data_mode_support(),
        Mode::ImageI32 => super::i32::ops::get_data_mode_support(),
        Mode::ImageF32 => super::f32::ops::get_data_mode_support(),
        Mode::ImageI16 => super::i16::ops::get_data_mode_support(),
        Mode::ImageI16L => super::i16l::ops::get_data_mode_support(),
        Mode::ImageI16B => super::i16b::ops::get_data_mode_support(),
        Mode::ImageI16N => super::i16n::ops::get_data_mode_support(),
        Mode::ImageLumaA16 => super::luma_a16::ops::get_data_mode_support(),
        Mode::ImageRgb16 => super::rgb16::ops::get_data_mode_support(),
        Mode::ImageRgba16 => super::rgba16::ops::get_data_mode_support(),
        Mode::ImageRgb32F => super::rgb32f::ops::get_data_mode_support(),
        Mode::ImageRgba32F => super::rgba32f::ops::get_data_mode_support(),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_get_data_mode(mode: Mode) -> ModeSupport {
    classify_get_data_support(mode).0
}

/// Exhaustive support declaration for the direct full-buffer GetData read.
/// TODO(pillow-rs#3ptb): verify typed byte lengths and direct view/copy receipts.
pub(crate) static GET_DATA_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::GetData, NO_INPUTS, classify_get_data_mode);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_get_data_band_mode(mode: Mode) -> ModeSupport {
    classify_get_data_support(mode).1
}

/// Allocated band reads compose caller-buffer and ExtractBand strategies where eligible.
/// TODO(pillow-rs#3ptb): verify mode-specific band counts and lazy child receipts.
pub(crate) static GET_DATA_BAND_SUPPORT: OperationSupport = OperationSupport::composed(
    OperationId::GetDataBand,
    NO_INPUTS,
    classify_get_data_band_mode,
    &[OperationId::GetDataBandInto, OperationId::ExtractBand],
);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_get_data_band_into_mode(mode: Mode) -> ModeSupport {
    classify_get_data_support(mode).2
}

/// Caller-owned band reads declare the existing scalar-mode rejection contract.
/// TODO(pillow-rs#3ptb): verify rejection order and output-buffer mutation receipts.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) static GET_DATA_BAND_INTO_SUPPORT: OperationSupport = OperationSupport::composed(
    OperationId::GetDataBandInto,
    NO_INPUTS,
    classify_get_data_band_into_mode,
    &[OperationId::ExtractBand],
);

/// Selects the exact-mode, serial formatted pixel reader.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn select_get_pixel(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    GET_PIXEL_SUPPORT.for_mode(mode).select_serial(context)
}

/// Selects the exact-mode, serial RGBA8 convenience reader.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn select_get_pixel_rgba(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    GET_PIXEL_RGBA_SUPPORT.for_mode(mode).select_serial(context)
}

/// Executes Pillow-shaped GetPixel after its declared exact-mode selection.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_get_pixel(
    image: &DynamicImage,
    x: u32,
    y: u32,
    selection: StrategySelection,
) -> Result<crate::image::FormattedPixelValue, PilError> {
    match image {
        DynamicImage::One(image) => super::one::ops::execute_get_pixel(image, x, y, selection),
        DynamicImage::ImageLuma8(image) => {
            super::luma8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageLumaA8(image) => {
            super::luma_a8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageLaPremultiplied8(image) => {
            super::la_premultiplied8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImagePalette8(image) => {
            super::palette8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImagePaletteAlpha8(image) => {
            super::palette_alpha8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgb8(image) => {
            super::rgb8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgba8(image) => {
            super::rgba8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgbPremultiplied8(image) => {
            super::rgb_premultiplied8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgbx8(image) => {
            super::rgbx8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageCmyk8(image) => {
            super::cmyk8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageYCbCr8(image) => {
            super::ycbcr8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageLab8(image) => {
            super::lab8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageHsv8(image) => {
            super::hsv8::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageI32(image) => super::i32::ops::execute_get_pixel(image, x, y, selection),
        DynamicImage::ImageF32(image) => super::f32::ops::execute_get_pixel(image, x, y, selection),
        DynamicImage::ImageI16(image) => super::i16::ops::execute_get_pixel(image, x, y, selection),
        DynamicImage::ImageI16L(image) => {
            super::i16l::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageI16B(image) => {
            super::i16b::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageI16N(image) => {
            super::i16n::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageLumaA16(image) => {
            super::luma_a16::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgb16(image) => {
            super::rgb16::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgba16(image) => {
            super::rgba16::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgb32F(image) => {
            super::rgb32f::ops::execute_get_pixel(image, x, y, selection)
        }
        DynamicImage::ImageRgba32F(image) => {
            super::rgba32f::ops::execute_get_pixel(image, x, y, selection)
        }
    }
}

/// Executes the allocation-free RGB binding path under the GetPixel declaration.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_get_pixel_rgb(
    image: &DynamicImage,
    x: u32,
    y: u32,
    selection: StrategySelection,
) -> Result<[u8; 3], PilError> {
    let DynamicImage::ImageRgb8(image) = image else {
        return Err(PilError::InternalError(
            "RGB GetPixel selection carried a non-RGB raster".into(),
        ));
    };
    super::rgb8::ops::execute_get_pixel_rgb(image, x, y, selection)
}

/// Executes the Rust/JavaScript fixed-RGBA8 pixel accessor.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_get_pixel_rgba(
    image: &DynamicImage,
    x: u32,
    y: u32,
    selection: StrategySelection,
) -> Result<[u8; 4], PilError> {
    super::helpers::pixel_access::validate_default_selection(
        selection,
        OperationId::GetPixelRgba,
        image.mode(),
    )?;
    Ok(super::helpers::pixel_access::rgba_pixel(image, x, y))
}

/// Selects the direct full-buffer read for the mode carried by the raster.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn select_get_data(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    GET_DATA_SUPPORT.for_mode(mode).select_serial(context)
}

/// Selects the allocated band-read strategy for the exact raster mode.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn select_get_data_band(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    GET_DATA_BAND_SUPPORT.for_mode(mode).select_serial(context)
}

/// Selects the caller-owned band-read CPU strategy for the exact raster mode.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn select_get_data_band_into(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    GET_DATA_BAND_INTO_SUPPORT
        .for_mode(mode)
        .select_serial(context)
}

#[path = "helpers/get_data_execution.rs"]
mod get_data_execution;
pub(crate) use get_data_execution::{
    get_data, get_data_band, get_data_band_byte_view, get_data_band_into, get_data_band_into_count,
    get_data_integer_samples, get_data_palette_indices_band_into, get_data_palette_indices_view,
    get_data_scalar_samples, supports_get_data_band_into, supports_get_data_band_terminal,
};

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_get_bbox_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::get_bbox_mode_support(),
        Mode::ImageLuma8 => super::luma8::ops::get_bbox_mode_support(),
        Mode::ImageLumaA8 => super::luma_a8::ops::get_bbox_mode_support(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::get_bbox_mode_support(),
        Mode::ImagePalette8 => super::palette8::ops::get_bbox_mode_support(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::get_bbox_mode_support(),
        Mode::ImageRgb8 => super::rgb8::ops::get_bbox_mode_support(),
        Mode::ImageRgba8 => super::rgba8::ops::get_bbox_mode_support(),
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::get_bbox_mode_support(),
        Mode::ImageRgbx8 => super::rgbx8::ops::get_bbox_mode_support(),
        Mode::ImageCmyk8 => super::cmyk8::ops::get_bbox_mode_support(),
        Mode::ImageYCbCr8 => super::ycbcr8::ops::get_bbox_mode_support(),
        Mode::ImageLab8 => super::lab8::ops::get_bbox_mode_support(),
        Mode::ImageHsv8 => super::hsv8::ops::get_bbox_mode_support(),
        Mode::ImageI32 => super::i32::ops::get_bbox_mode_support(),
        Mode::ImageF32 => super::f32::ops::get_bbox_mode_support(),
        Mode::ImageI16 => super::i16::ops::get_bbox_mode_support(),
        Mode::ImageI16L => super::i16l::ops::get_bbox_mode_support(),
        Mode::ImageI16B => super::i16b::ops::get_bbox_mode_support(),
        Mode::ImageI16N => super::i16n::ops::get_bbox_mode_support(),
        Mode::ImageLumaA16 => super::luma_a16::ops::get_bbox_mode_support(),
        Mode::ImageRgb16 => super::rgb16::ops::get_bbox_mode_support(),
        Mode::ImageRgba16 => super::rgba16::ops::get_bbox_mode_support(),
        Mode::ImageRgb32F => super::rgb32f::ops::get_bbox_mode_support(),
        Mode::ImageRgba32F => super::rgba32f::ops::get_bbox_mode_support(),
    }
}

/// Exhaustive GetBBox support aggregated from exact-mode owners.
/// Historical parity covered 3,013 Default cases and 12 non-default CPU
/// fallback guards before AVX-512F routes were added. Current outputs, faults,
/// route receipts, and latency remain unverified.
pub(crate) static GET_BBOX_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::GetBBox, &[], classify_get_bbox_mode);

// GetProjection's public support and execution are kept beside the analysis entry point.
pub(crate) use super::helpers::projection::ProjectionOutput;

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn classify_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::get_projection_mode_support(),
        Mode::ImageLuma8 => super::luma8::ops::get_projection_mode_support(),
        Mode::ImageLumaA8 => super::luma_a8::ops::get_projection_mode_support(),
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::get_projection_mode_support(),
        Mode::ImagePalette8 => super::palette8::ops::get_projection_mode_support(),
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::get_projection_mode_support(),
        Mode::ImageRgb8 => super::rgb8::ops::SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::get_projection_mode_support(),
        Mode::ImageRgbPremultiplied8 => {
            super::rgb_premultiplied8::ops::get_projection_mode_support()
        }
        Mode::ImageRgbx8 => super::rgbx8::ops::get_projection_mode_support(),
        Mode::ImageCmyk8 => super::cmyk8::ops::SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::get_projection_mode_support(),
        Mode::ImageLab8 => super::lab8::ops::get_projection_mode_support(),
        Mode::ImageHsv8 => super::hsv8::ops::get_projection_mode_support(),
        Mode::ImageI32 => super::i32::ops::get_projection_mode_support(),
        Mode::ImageF32 => super::f32::ops::get_projection_mode_support(),
        Mode::ImageI16 => super::i16::ops::get_projection_mode_support(),
        Mode::ImageI16L => super::i16l::ops::get_projection_mode_support(),
        Mode::ImageI16B => super::i16b::ops::get_projection_mode_support(),
        Mode::ImageI16N => super::i16n::ops::get_projection_mode_support(),
        Mode::ImageLumaA16 => super::luma_a16::ops::get_projection_mode_support(),
        Mode::ImageRgb16 => super::rgb16::ops::get_projection_mode_support(),
        Mode::ImageRgba16 => super::rgba16::ops::get_projection_mode_support(),
        Mode::ImageRgb32F => super::rgb32f::ops::get_projection_mode_support(),
        Mode::ImageRgba32F => super::rgba32f::ops::get_projection_mode_support(),
    }
}

/// Exhaustive support declaration for direct materialized GetProjection.
/// TODO(pillow-rs#3ptb): run the declared 25-mode cases through every CPU
/// architecture selector, including fallback receipts and direct/fused routes.
pub(crate) static SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::GetProjection, NO_INPUTS, classify_mode);

/// Prepared direct projection, retaining the exact mode and architecture choice.
pub(crate) struct PreparedProjection<'a> {
    image: &'a DynamicImage,
    mode: Mode,
    selection: StrategySelection,
}

impl PreparedProjection<'_> {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2026-12-12; support=25-modes; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<ProjectionOutput, PilError> {
        if self.image.mode() != self.mode {
            return Err(PilError::InternalError(
                "GetProjection prepared mode did not match its DynamicImage tag".into(),
            ));
        }
        match self.image {
            DynamicImage::One(image) => super::one::ops::execute_projection(image, self.selection),
            DynamicImage::ImageLuma8(image) => {
                super::luma8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageLumaA8(image) => super::luma_a8::ops::execute_projection(
                image,
                image.hidden_pixel_lanes(),
                self.selection,
            ),
            DynamicImage::ImageLaPremultiplied8(image) => {
                super::la_premultiplied8::ops::execute_projection(
                    image,
                    image.hidden_pixel_lanes(),
                    self.selection,
                )
            }
            DynamicImage::ImagePalette8(image) => {
                super::palette8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImagePaletteAlpha8(image) => {
                super::palette_alpha8::ops::execute_projection(
                    image,
                    image.hidden_pixel_lanes(),
                    self.selection,
                )
            }
            DynamicImage::ImageRgb8(image) => {
                super::rgb8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgba8(image) => {
                super::rgba8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgbPremultiplied8(image) => {
                super::rgb_premultiplied8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgbx8(image) => {
                super::rgbx8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageCmyk8(image) => {
                super::cmyk8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageYCbCr8(image) => {
                super::ycbcr8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageLab8(image) => {
                super::lab8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageHsv8(image) => {
                super::hsv8::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageI32(image) => {
                super::i32::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageF32(image) => {
                super::f32::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageI16(image) => {
                super::i16::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageI16L(image) => {
                super::i16l::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageI16B(image) => {
                super::i16b::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageI16N(image) => {
                super::i16n::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageLumaA16(image) => {
                super::luma_a16::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgb16(image) => {
                super::rgb16::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgba16(image) => {
                super::rgba16::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgb32F(image) => {
                super::rgb32f::ops::execute_projection(image, self.selection)
            }
            DynamicImage::ImageRgba32F(image) => {
                super::rgba32f::ops::execute_projection(image, self.selection)
            }
        }
    }
}

/// Resolve the exact mode declaration and architecture before scanning pixels.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    context: &ExecutionContext,
) -> Result<PreparedProjection<'a>, PilError> {
    let mode = image.mode();
    let selection = select(
        context,
        mode,
        image.width(),
        image.height(),
        image.as_bytes().len(),
    )?;
    Ok(PreparedProjection {
        image,
        mode,
        selection,
    })
}

/// Execute the prepared native RGB8 strategy for terminal CPU fusion.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_rgb8_selected(
    image: &crate::raster::RgbImage,
    selection: StrategySelection,
) -> Result<ProjectionOutput, PilError> {
    super::rgb8::ops::execute(image, selection)
}

/// Execute the prepared native CMYK8 strategy for terminal CPU fusion.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_cmyk8_selected(
    image: &crate::raster::RgbaImage,
    selection: StrategySelection,
) -> Result<ProjectionOutput, PilError> {
    super::cmyk8::ops::execute(image, selection)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn select(
    context: &ExecutionContext,
    mode: Mode,
    width: u32,
    height: u32,
    byte_len: usize,
) -> Result<StrategySelection, PilError> {
    SUPPORT.for_mode(mode).select(
        context,
        StrategyInputs {
            width,
            height,
            byte_len: Some(byte_len),
            palette: PaletteKnowledge::Unknown,
            request: RequestFacts::Unspecified,
        },
    )
}
