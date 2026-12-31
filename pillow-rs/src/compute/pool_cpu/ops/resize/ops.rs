//! Resize operation contracts and prepared mode-strategy selection.
//!
//! Boxed Resize keeps Pillow's float32 bounds, crop/pass-elision, public
//! validation order, and vertical-first tall-image composition. Public and
//! nested geometry callers enter prepared plans with the injected context.
//! One and P normalize to nearest before mode and architecture selection;
//! their Default routes remain serial fallbacks when no vector route applies.
//! Rayon scheduling belongs to Parallel CPU.
//! TODO(pillow-rs#3ptb): verify exact-mode output, boxed validation/error
//! ordering, empty/zero-axis cases, overlong direct-Rust carriers and hidden
//! lanes, NaN/non-finite box behavior through preparation and Default
//! coefficient generation, native x86 AVX-512F nearest output and receipts for
//! RGBA/RGBa/RGBX/CMYK, nearest SIMD receipts that distinguish shuffle blocks
//! from scalar gather blocks, and requested-architecture fallback receipts
//! across the frozen CPU matrix.
//! TODO(pillow-rs#3ptb): parity-check the declared LA/RGBA fused
//! reducing-gap child and its serial architecture fallback.
//! Shared coefficient and F32/I32 sample decoding use fallible APIs. Required
//! CPU Resize work propagates `MemoryError`; optional strategy proofs decline
//! when a temporary reservation fails.
//! Resize/ResizeBoxed now compose omitted lanes at the prepared execution
//! boundary. Current fused Resize-to-Pad owners are L and RGBX; neither has
//! omitted physical lanes. Compact modes use prepared Resize followed by Pad.
//! Reducing-gap routing declares both the conditional Reduce child and the
//! fused straight-alpha ResizeBoxed child, including its serial support.
//! Wrapper and prepared admission select from these same mode routes.

use crate::compute::registry::support::{
    ModeSupport, OperationId, OperationModeRoute, OperationRouteGuard, OperationRouteInputs,
    OperationRoutePath, OperationSupport,
};
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_resize(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::SUPPORT,
        Mode::ImageI32 => super::i32::ops::SUPPORT,
        Mode::ImageF32 => super::f32::ops::SUPPORT,
        Mode::ImageI16 => super::i16::ops::SUPPORT,
        Mode::ImageI16L => super::i16l::ops::SUPPORT,
        Mode::ImageI16B => super::i16b::ops::SUPPORT,
        Mode::ImageI16N => super::i16n::ops::SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::SUPPORT,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_boxed_resize(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::BOXED_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::BOXED_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::BOXED_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::BOXED_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::BOXED_SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::BOXED_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::BOXED_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::BOXED_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::BOXED_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::BOXED_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::BOXED_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::BOXED_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::BOXED_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::BOXED_SUPPORT,
        Mode::ImageI32 => super::i32::ops::BOXED_SUPPORT,
        Mode::ImageF32 => super::f32::ops::BOXED_SUPPORT,
        Mode::ImageI16 => super::i16::ops::BOXED_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::BOXED_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::BOXED_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::BOXED_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::BOXED_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::BOXED_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::BOXED_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::BOXED_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::BOXED_SUPPORT,
    }
}

/// Modes whose boxed Resize contract uses Pillow's vertical-first tall pass.
const TALL_BOXED_PASS_ORDER_MODES: &[Mode] = &[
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
    Mode::ImageI32,
    Mode::ImageI16,
    Mode::ImageI16L,
    Mode::ImageI16B,
    Mode::ImageI16N,
];

/// Resolves the declared tall-boxed strategy from the prepared Mode.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn uses_tall_boxed_pass_order(mode: Mode) -> bool {
    TALL_BOXED_PASS_ORDER_MODES.contains(&mode)
}

/// Reports whether a non-nearest exact crop must retain straight-alpha filtering.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn boxed_crop_must_filter_alpha(mode: Mode) -> bool {
    matches!(mode, Mode::ImageLumaA8 | Mode::ImageRgba8)
}

/// Exhaustive source-mode support for ordinary Resize.
/// Child strategies composed by the Pillow Resize wrapper.
const COMPOSED_OPERATIONS: &[OperationId] = &[OperationId::Reduce, OperationId::ResizeBoxed];

const REDUCING_GAP_REDUCE_GUARDS: &[OperationRouteGuard] =
    &[OperationRouteGuard::ReducingGapPreReductionSelected];
const REDUCING_GAP_FUSED_RESIZE_GUARDS: &[OperationRouteGuard] =
    &[OperationRouteGuard::ReducingGapFusedResizeSelected];
const REDUCING_GAP_REDUCE_PATHS: &[OperationRoutePath] =
    &[OperationRoutePath::ConditionalPipelineChild {
        operation: OperationId::Reduce,
        guards: REDUCING_GAP_REDUCE_GUARDS,
        support: None,
    }];

const REDUCING_GAP_LA_PATHS: &[OperationRoutePath] =
    &[OperationRoutePath::ConditionalPipelineChild {
        operation: OperationId::ResizeBoxed,
        guards: REDUCING_GAP_FUSED_RESIZE_GUARDS,
        support: Some(ModeSupport::serial(
            OperationId::ResizeBoxed,
            Mode::ImageLumaA8,
            super::helpers::support::INPUTS,
        )),
    }];

const REDUCING_GAP_RGBA_PATHS: &[OperationRoutePath] =
    &[OperationRoutePath::ConditionalPipelineChild {
        operation: OperationId::ResizeBoxed,
        guards: REDUCING_GAP_FUSED_RESIZE_GUARDS,
        support: Some(ModeSupport::serial(
            OperationId::ResizeBoxed,
            Mode::ImageRgba8,
            super::helpers::support::INPUTS,
        )),
    }];

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_resize_route_paths(mode: Mode) -> &'static [OperationRoutePath] {
    match mode {
        Mode::One | Mode::ImagePalette8 => &[],
        Mode::ImageLumaA8 => REDUCING_GAP_LA_PATHS,
        Mode::ImageRgba8 => REDUCING_GAP_RGBA_PATHS,
        Mode::ImageLuma8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => REDUCING_GAP_REDUCE_PATHS,
    }
}

/// Selects the declared reducing-gap child and any specialized child support.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn select_reducing_gap_child(
    mode: Mode,
    pre_reduction_selected: bool,
    fused_resize_selected: bool,
) -> Option<(OperationId, Option<ModeSupport>)> {
    SUPPORT.conditional_pipeline_child_contract(
        mode,
        OperationRouteInputs {
            requested_backend: None,
            architecture: None,
            width: 0,
            height: 0,
            loaded_image: None,
            byte_storage_length_matches_pixel_count: None,
            reducing_gap_pre_reduction_selected: Some(pre_reduction_selected),
            reducing_gap_fused_resize_selected: Some(fused_resize_selected),
            draw_context_mode: None,
            bitmap_mask_mode: None,
            draw_embedded_color: None,
            draw_text_stroke_width_zero: None,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn classify_resize_route(mode: Mode) -> OperationModeRoute {
    OperationModeRoute::Prepared {
        support: classify_resize(mode),
        intermediate_mode: None,
        paths: classify_resize_route_paths(mode),
    }
}

pub(crate) static SUPPORT: OperationSupport = OperationSupport::routed(
    OperationId::Resize,
    super::helpers::support::INPUTS,
    classify_resize_route,
    COMPOSED_OPERATIONS,
);

/// Exhaustive source-mode support for boxed Resize.
pub(crate) static BOXED_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::ResizeBoxed,
    super::helpers::support::INPUTS,
    classify_boxed_resize,
);

/// Resolve exact-mode filter policy before selecting or preparing a kernel.
#[path = "helpers/prepared.rs"]
mod prepared;
pub(crate) use prepared::{
    PreparedResize, effective_filter, prepare_direct, prepare_direct_with_reducing_gap_selection,
    prepare_direct_with_selection, prepare_pipeline,
};
