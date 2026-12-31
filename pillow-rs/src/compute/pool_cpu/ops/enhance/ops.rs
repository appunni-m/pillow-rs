//! Enhancement support contracts and prepared mode dispatch.
//!
//! Exact mode support and prepared strategy composition for enhancement ops.
//! The shared Blend strategy applies its float32 formula to retained physical
//! lanes when both inputs carry them. Brightness, prepared Color Saturation, and
//! direct Contrast map retained lanes in their mode-aware wrappers. Sharpness
//! maps the Pillow filter's border/interior lane behavior before its final blend.
//!
//! The remaining exact modes do not have a successful Contrast composition:
//! One, indexed, numeric, and I;16 identities reach Blend after their existing
//! base conversion, where Blend rejects them with `image has wrong mode`; the
//! five internal high-depth identities reject the L-to-source base conversion
//! with the same error. La and RGBa retain their distinct base-conversion
//! errors. Keep this conversion-first wrapper route so eager error timing and
//! output behavior remain unchanged. Contrast has native-byte LUT owners for
//! L, LA, RGB, RGBA, RGBX, CMYK,
//! YCbCr, and HSV. LAB uses a Rust-only composed route because Pillow cannot
//! convert LAB to L for `ImageEnhance.Contrast`.
//! `Image::enhance_color` also retains
//! conversion/blend routes for modes outside its six native strategies; add
//! exact-mode strategies only after preserving their conversion, error, and
//! output contracts. The enhancer wrappers consult the operation support
//! declarations and preserve an explicitly pinned backend on the final lazy
//! blend. The public
//! `Image::enhance_sharpness` entry queues work for the prepared CPU strategies;
//! Source review traces this route through registry preparation, injected
//! context, exact DynamicImage mode, and selected architecture. All 22 accepted
//! modes return their exact typed output; One/P/PA retain their declared
//! rejections. The six Pillow-native byte modes preserve the archived Default
//! channel, border, alpha, and RGBX behavior, and their seven vector entries
//! route through the matching mode-owned kernels. RGBa, YCbCr, and HSV also
//! have Pillow Sharpness routes; their CPU Default declarations keep the Python
//! wrapper on its retained Filter(SMOOTH)-then-Blend path. Thirteen accepted
//! modes remain exact native extensions marked `NO_PILLOW_SUPPORT` in their
//! owners. The parity loader promotes the existing La, RGBa, YCbCr, and HSV
//! Sharpness inputs to Pillow comparisons without rewriting the immutable
//! corpus; those live comparisons and their receipts remain pending. No
//! standalone SIMD registration remains active, and compatibility requests
//! enter through CPU context selection.
//! ImageI32 and ImageF32 Sharpness read and write their exact little-endian
//! scalar samples in the existing four-byte carrier; these native routes are
//! core extensions and are not reported as Pillow parity.

// TODO(pillow-rs#3ptb): verify the eleven native AVX-512F Sharpness candidates
// against Default outputs and fault contracts, including fallback boundaries,
// finite f64-to-f32 overflow, native x86 selection, and complete-call latency
// before calling them complete.

use crate::compute::ExecutionContext;
use crate::compute::helpers::enhance::ContrastBase;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationInputs, OperationModeRoute,
    OperationRouteOutcome, OperationRouteStage, OperationSupport, OutputModeRule, RejectionKind,
    StrategySelection, SupportScope,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, ImageBuffer, Mode, Pixel};

macro_rules! declare_color_saturation_modes {
    ($($mode:ident => $module:ident),+ $(,)?) => {
        enum PreparedColorSaturationMode<'a> {
            $($mode(super::$module::ops::Strategy<'a>),)+
        }

        pub(crate) struct PreparedColorSaturation<'a> {
            source: &'a DynamicImage,
            factor: f64,
            strategy: PreparedColorSaturationMode<'a>,
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        fn classify_color_saturation_mode(mode: Mode) -> ModeSupport {
            match mode {
                $(Mode::$mode => super::$module::ops::COLOR_SATURATION_SUPPORT,)+
                Mode::One
                | Mode::ImageLaPremultiplied8
                | Mode::ImagePalette8
                | Mode::ImagePaletteAlpha8
                | Mode::ImageRgbPremultiplied8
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
                | Mode::ImageRgba32F => ModeSupport::Rejected {
                    mode,
                    reason: "image has wrong mode",
                    kind: RejectionKind::ValueError,
                },
            }
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        fn prepare_color_saturation_mode<'a>(
            image: &'a DynamicImage,
            facts: crate::compute::registry::support::StrategyInputs,
            factor: f64,
            context: &ExecutionContext,
        ) -> Result<PreparedColorSaturation<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(source) => super::$module::ops::prepare_color_saturation(
                    source, facts.with_color_saturation(factor), factor, context,
                ).map(|strategy| PreparedColorSaturation {
                    source: image,
                    factor,
                    strategy: PreparedColorSaturationMode::$mode(strategy),
                }),)+
                DynamicImage::One(_)
                | DynamicImage::ImageLaPremultiplied8(_)
                | DynamicImage::ImagePalette8(_)
                | DynamicImage::ImagePaletteAlpha8(_)
                | DynamicImage::ImageRgbPremultiplied8(_)
                | DynamicImage::ImageYCbCr8(_)
                | DynamicImage::ImageLab8(_)
                | DynamicImage::ImageHsv8(_)
                | DynamicImage::ImageI32(_)
                | DynamicImage::ImageF32(_)
                | DynamicImage::ImageI16(_)
                | DynamicImage::ImageI16L(_)
                | DynamicImage::ImageI16B(_)
                | DynamicImage::ImageI16N(_)
                | DynamicImage::ImageLumaA16(_)
                | DynamicImage::ImageRgb16(_)
                | DynamicImage::ImageRgba16(_)
                | DynamicImage::ImageRgb32F(_)
                | DynamicImage::ImageRgba32F(_) => {
                    Err(rejected_color_saturation_error(image.mode()))
                }
            }
        }

        impl PreparedColorSaturation<'_> {
            // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match &self.strategy {
                    $(PreparedColorSaturationMode::$mode(strategy) => strategy.selection(),)+
                }
            }

            // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                let source = self.source;
                let factor = self.factor;
                let mut output = match self.strategy {
                    $(PreparedColorSaturationMode::$mode(strategy) => {
                        super::$module::ops::execute_color_saturation(strategy)
                    },)+
                }?;
                super::helpers::native::carry_color_saturation_hidden_lanes(
                    source,
                    &mut output,
                    factor,
                )?;
                Ok(output)
            }
        }
    };
}

declare_color_saturation_modes! {
    ImageLuma8 => luma8,
    ImageLumaA8 => luma_a8,
    ImageRgb8 => rgb8,
    ImageRgba8 => rgba8,
    ImageRgbx8 => rgbx8,
    ImageCmyk8 => cmyk8,
}

const COLOR_SATURATION_CHILDREN: &[OperationId] = &[OperationId::Convert, OperationId::BlendModule];
const COLOR_SATURATION_CONVERT_BLEND: &[OperationId] = &[
    OperationId::Convert,
    OperationId::Convert,
    OperationId::BlendModule,
];
const COLOR_SATURATION_SOURCE_CONVERSION: &[OperationId] = &[OperationId::Convert];
const COLOR_SATURATION_ROUND_TRIP: &[OperationId] = &[OperationId::Convert, OperationId::Convert];

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
const fn color_saturation_intermediate_mode(mode: Mode) -> Mode {
    if mode.uppercase_a_band_index().is_some() {
        Mode::ImageLumaA8
    } else {
        Mode::ImageLuma8
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn composed_color_saturation_route(
    mode: Mode,
    scope: SupportScope,
    operations: &'static [OperationId],
    outcome: OperationRouteOutcome,
) -> OperationModeRoute {
    OperationModeRoute::ComposedFallback {
        mode,
        intermediate_mode: Some(color_saturation_intermediate_mode(mode)),
        scope,
        operations,
        output: OutputModeRule::Preserve,
        outcome,
        prepared_support: classify_color_saturation_mode(mode),
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn color_saturation_rejection(
    mode: Mode,
    scope: SupportScope,
    operations: &'static [OperationId],
    stage: OperationRouteStage,
    reason: &'static str,
) -> OperationModeRoute {
    composed_color_saturation_route(
        mode,
        scope,
        operations,
        OperationRouteOutcome::Rejects {
            stage,
            reason,
            kind: RejectionKind::ValueError,
        },
    )
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn color_saturation_composed_route(mode: Mode) -> OperationModeRoute {
    match mode {
        Mode::ImageYCbCr8 | Mode::ImageLab8 | Mode::ImageHsv8 => composed_color_saturation_route(
            mode,
            SupportScope::Pillow,
            COLOR_SATURATION_CONVERT_BLEND,
            OperationRouteOutcome::Produces,
        ),
        Mode::One
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N => color_saturation_rejection(
            mode,
            SupportScope::Pillow,
            COLOR_SATURATION_CONVERT_BLEND,
            OperationRouteStage::ChildAdmission,
            "image has wrong mode",
        ),
        Mode::ImageLaPremultiplied8 => color_saturation_rejection(
            mode,
            SupportScope::Pillow,
            COLOR_SATURATION_SOURCE_CONVERSION,
            OperationRouteStage::SourceConversion,
            "conversion from La to L not supported",
        ),
        Mode::ImageRgbPremultiplied8 => color_saturation_rejection(
            mode,
            SupportScope::Pillow,
            COLOR_SATURATION_SOURCE_CONVERSION,
            OperationRouteStage::WrapperGuard,
            "conversion from L to RGBa not supported",
        ),
        // NO_PILLOW_SUPPORT: internal high-depth modes have no ColorSaturation route.
        Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => color_saturation_rejection(
            mode,
            SupportScope::CoreOnly {
                reason: "ColorSaturation's wrapper conversion route has no Pillow mode identity",
            },
            COLOR_SATURATION_ROUND_TRIP,
            OperationRouteStage::ResultConversion,
            "image has wrong mode",
        ),
        Mode::ImageLuma8
        | Mode::ImageLumaA8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8 => unreachable!("native ColorSaturation route was already selected"),
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn classify_color_saturation_route(mode: Mode) -> OperationModeRoute {
    let prepared_support = classify_color_saturation_mode(mode);
    if matches!(prepared_support, ModeSupport::Supported { .. }) {
        OperationModeRoute::Prepared {
            support: prepared_support,
            intermediate_mode: Some(color_saturation_intermediate_mode(mode)),
            paths: &[],
        }
    } else {
        color_saturation_composed_route(mode)
    }
}

trait ContrastLaneContext {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn lane_context(&self) -> Option<(ContrastBase, f64)>;
}

impl<'a, P> ContrastLaneContext for Prepared<(&'a ImageBuffer<P, Vec<u8>>, ContrastBase, f64)>
where
    P: Pixel<Subpixel = u8>,
{
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn lane_context(&self) -> Option<(ContrastBase, f64)> {
        Some((self.implementation.1, self.implementation.2))
    }
}

impl<'a> ContrastLaneContext for super::lab8::ops::ContrastStrategy<'a> {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn lane_context(&self) -> Option<(ContrastBase, f64)> {
        None
    }
}

macro_rules! declare_contrast_modes {
    ($($mode:ident => $module:ident),+ $(,)?) => {
        // LAB owns its prepared contrast base and child selections. Keep the
        // strategy inline to avoid a heap allocation on every contrast call.
        #[allow(clippy::large_enum_variant)]
        enum PreparedContrastMode<'a> {
            $($mode(super::$module::ops::ContrastStrategy<'a>),)+
        }

        pub(crate) struct PreparedContrast<'a> {
            source: &'a DynamicImage,
            lane_context: Option<(ContrastBase, f64)>,
            strategy: PreparedContrastMode<'a>,
        }

        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(super) fn classify_contrast_mode(mode: Mode) -> ModeSupport {
            match mode {
                $(Mode::$mode => super::$module::ops::CONTRAST_SUPPORT,)+
                Mode::ImageLaPremultiplied8 => ModeSupport::Rejected {
                    mode,
                    reason: "conversion from La to L not supported",
                    kind: RejectionKind::ValueError,
                },
                Mode::One
                | Mode::ImagePalette8
                | Mode::ImagePaletteAlpha8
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
                | Mode::ImageRgba32F => ModeSupport::Rejected {
                    mode,
                    reason: "image has wrong mode",
                    kind: RejectionKind::ValueError,
                },
                Mode::ImageRgbPremultiplied8 => ModeSupport::Rejected {
                    mode,
                    reason: "conversion from L to RGBa not supported",
                    kind: RejectionKind::ValueError,
                },
            }
        }

        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(super) fn prepare_contrast_mode<'a>(
            image: &'a DynamicImage,
            facts: crate::compute::registry::support::StrategyInputs,
            factor: f64,
            context: &ExecutionContext,
        ) -> Result<PreparedContrast<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(source) => super::$module::ops::prepare_contrast(
                    source, facts, factor, context,
                ).map(|strategy| PreparedContrast {
                    source: image,
                    lane_context: strategy.lane_context(),
                    strategy: PreparedContrastMode::$mode(strategy),
                }),)+
                DynamicImage::One(_)
                | DynamicImage::ImageLaPremultiplied8(_)
                | DynamicImage::ImagePalette8(_)
                | DynamicImage::ImagePaletteAlpha8(_)
                | DynamicImage::ImageRgbPremultiplied8(_)
                | DynamicImage::ImageI32(_)
                | DynamicImage::ImageF32(_)
                | DynamicImage::ImageI16(_)
                | DynamicImage::ImageI16L(_)
                | DynamicImage::ImageI16B(_)
                | DynamicImage::ImageI16N(_)
                | DynamicImage::ImageLumaA16(_)
                | DynamicImage::ImageRgb16(_)
                | DynamicImage::ImageRgba16(_)
                | DynamicImage::ImageRgb32F(_)
                | DynamicImage::ImageRgba32F(_) => {
                    Err(rejected_contrast_error(image.mode()))
                }
            }
        }

        impl PreparedContrast<'_> {
            // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match &self.strategy {
                    $(PreparedContrastMode::$mode(strategy) => strategy.selection(),)+
                }
            }

            // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
            pub(crate) fn composed_selections(&self) -> &[StrategySelection] {
                match &self.strategy {
                    $(PreparedContrastMode::$mode(strategy) => strategy.composed_selections(),)+
                }
            }

            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                let source = self.source;
                let lane_context = self.lane_context;
                let mut output = match self.strategy {
                    $(PreparedContrastMode::$mode(strategy) => {
                        super::$module::ops::execute_contrast(strategy)
                    },)+
                }?;
                if let Some((base, factor)) = lane_context {
                    super::helpers::contrast::carry_hidden_lanes(
                        source,
                        &mut output,
                        &base,
                        factor,
                    )?;
                }
                Ok(output)
            }
        }
    };
}

declare_contrast_modes! {
    ImageLuma8 => luma8,
    ImageLumaA8 => luma_a8,
    ImageRgb8 => rgb8,
    ImageRgba8 => rgba8,
    ImageRgbx8 => rgbx8,
    ImageCmyk8 => cmyk8,
    ImageYCbCr8 => ycbcr8,
    ImageHsv8 => hsv8,
    ImageLab8 => lab8,
}

macro_rules! declare_brightness_modes {
    ($($mode:ident => $module:ident),+ $(,)?) => {
        enum PreparedBrightnessMode<'a> {
            $($mode(super::$module::ops::Strategy<'a>),)+
        }

        pub(crate) struct PreparedBrightness<'a> {
            source: &'a DynamicImage,
            factor: f64,
            strategy: PreparedBrightnessMode<'a>,
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        fn classify_mode(mode: Mode) -> ModeSupport {
            match mode {
                $(Mode::$mode => super::$module::ops::SUPPORT,)+
                Mode::One | Mode::ImagePalette8 | Mode::ImagePaletteAlpha8 => ModeSupport::Rejected {
                    mode,
                    reason: "image has wrong mode",
                    kind: RejectionKind::ValueError,
                },
            }
        }

        // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
        fn prepare_mode<'a>(
            image: &'a DynamicImage,
            facts: crate::compute::registry::support::StrategyInputs,
            factor: f64,
            context: &ExecutionContext,
        ) -> Result<PreparedBrightnessMode<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(source) => super::$module::ops::prepare(source, facts, factor, context)
                    .map(PreparedBrightnessMode::$mode),)+
                DynamicImage::One(_)
                | DynamicImage::ImagePalette8(_)
                | DynamicImage::ImagePaletteAlpha8(_) => {
                    Err(rejected_error(image.mode()))
                }
            }
        }

        impl PreparedBrightness<'_> {
            // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match &self.strategy {
                    $(PreparedBrightnessMode::$mode(strategy) => strategy.selection(),)+
                }
            }

            // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                let source = self.source;
                let factor = self.factor;
                let mut output = match self.strategy {
                    $(PreparedBrightnessMode::$mode(strategy) => super::$module::ops::execute(strategy),)+
                }?;
                super::helpers::native::carry_brightness_hidden_lanes(
                    source,
                    &mut output,
                    factor,
                )?;
                Ok(output)
            }
        }
    };
}

declare_brightness_modes! {
    ImageLuma8 => luma8,
    ImageLumaA8 => luma_a8,
    ImageLaPremultiplied8 => la_premultiplied8,
    ImageRgb8 => rgb8,
    ImageRgba8 => rgba8,
    ImageRgbPremultiplied8 => rgb_premultiplied8,
    ImageRgbx8 => rgbx8,
    ImageCmyk8 => cmyk8,
    ImageYCbCr8 => ycbcr8,
    ImageLab8 => lab8,
    ImageHsv8 => hsv8,
    ImageI32 => i32,
    ImageF32 => f32,
    ImageI16 => i16,
    ImageI16L => i16l,
    ImageI16B => i16b,
    ImageI16N => i16n,
    ImageLumaA16 => luma_a16,
    ImageRgb16 => rgb16,
    ImageRgba16 => rgba16,
    ImageRgb32F => rgb32f,
    ImageRgba32F => rgba32f,
}

const SHARPNESS_INPUTS: &[InputContract] = &[InputContract::SharpnessFactor];

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn classify_sharpness_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => ModeSupport::Rejected {
            mode,
            reason: "image has wrong mode",
            kind: RejectionKind::ValueError,
        },
        Mode::ImagePalette8 => ModeSupport::Rejected {
            mode,
            reason: "cannot filter palette images",
            kind: RejectionKind::ValueError,
        },
        Mode::ImagePaletteAlpha8 => ModeSupport::Rejected {
            mode,
            reason: "image has wrong mode",
            kind: RejectionKind::ValueError,
        },
        Mode::ImageLuma8 => super::luma8::ops::SHARPNESS_SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::SHARPNESS_SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::SHARPNESS_SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::SHARPNESS_SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::SHARPNESS_SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::SHARPNESS_SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::SHARPNESS_SUPPORT,
        Mode::ImageI32 => super::i32::ops::SHARPNESS_SUPPORT,
        Mode::ImageF32 => super::f32::ops::SHARPNESS_SUPPORT,
        Mode::ImageI16 => super::i16::ops::SHARPNESS_SUPPORT,
        Mode::ImageI16L => super::i16l::ops::SHARPNESS_SUPPORT,
        Mode::ImageI16B => super::i16b::ops::SHARPNESS_SUPPORT,
        Mode::ImageI16N => super::i16n::ops::SHARPNESS_SUPPORT,
        Mode::ImageLumaA16 => super::luma_a16::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgb16 => super::rgb16::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgba16 => super::rgba16::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgb32F => super::rgb32f::ops::SHARPNESS_SUPPORT,
        Mode::ImageRgba32F => super::rgba32f::ops::SHARPNESS_SUPPORT,
    }
}

/// Exhaustive exact-mode Sharpness support and same-mode Default fallback.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) static SHARPNESS_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::Sharpness,
    SHARPNESS_INPUTS,
    classify_sharpness_mode,
);

/// A concrete Sharpness mode strategy prepared by that mode’s owner.
pub(crate) enum PreparedSharpness<'a> {
    ImageLuma8(super::luma8::ops::SharpnessStrategy<'a>),
    ImageLumaA8(super::luma_a8::ops::SharpnessStrategy<'a>),
    ImageLaPremultiplied8(super::la_premultiplied8::ops::SharpnessStrategy<'a>),
    ImageRgb8(super::rgb8::ops::SharpnessStrategy<'a>),
    ImageRgba8(super::rgba8::ops::SharpnessStrategy<'a>),
    ImageRgbPremultiplied8(super::rgb_premultiplied8::ops::SharpnessStrategy<'a>),
    ImageRgbx8(super::rgbx8::ops::SharpnessStrategy<'a>),
    ImageCmyk8(super::cmyk8::ops::SharpnessStrategy<'a>),
    ImageYCbCr8(super::ycbcr8::ops::SharpnessStrategy<'a>),
    ImageLab8(super::lab8::ops::SharpnessStrategy<'a>),
    ImageHsv8(super::hsv8::ops::SharpnessStrategy<'a>),
    ImageI32(super::i32::ops::SharpnessStrategy<'a>),
    ImageF32(super::f32::ops::SharpnessStrategy<'a>),
    ImageI16(super::i16::ops::SharpnessStrategy<'a>),
    ImageI16L(super::i16l::ops::SharpnessStrategy<'a>),
    ImageI16B(super::i16b::ops::SharpnessStrategy<'a>),
    ImageI16N(super::i16n::ops::SharpnessStrategy<'a>),
    ImageLumaA16(super::luma_a16::ops::SharpnessStrategy<'a>),
    ImageRgb16(super::rgb16::ops::SharpnessStrategy<'a>),
    ImageRgba16(super::rgba16::ops::SharpnessStrategy<'a>),
    ImageRgb32F(super::rgb32f::ops::SharpnessStrategy<'a>),
    ImageRgba32F(super::rgba32f::ops::SharpnessStrategy<'a>),
}

impl PreparedSharpness<'_> {
    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        match self {
            Self::ImageLuma8(strategy) => strategy.selection(),
            Self::ImageLumaA8(strategy) => strategy.selection(),
            Self::ImageLaPremultiplied8(strategy) => strategy.selection(),
            Self::ImageRgb8(strategy) => strategy.selection(),
            Self::ImageRgba8(strategy) => strategy.selection(),
            Self::ImageRgbPremultiplied8(strategy) => strategy.selection(),
            Self::ImageRgbx8(strategy) => strategy.selection(),
            Self::ImageCmyk8(strategy) => strategy.selection(),
            Self::ImageYCbCr8(strategy) => strategy.selection(),
            Self::ImageLab8(strategy) => strategy.selection(),
            Self::ImageHsv8(strategy) => strategy.selection(),
            Self::ImageI32(strategy) => strategy.selection(),
            Self::ImageF32(strategy) => strategy.selection(),
            Self::ImageI16(strategy) => strategy.selection(),
            Self::ImageI16L(strategy) => strategy.selection(),
            Self::ImageI16B(strategy) => strategy.selection(),
            Self::ImageI16N(strategy) => strategy.selection(),
            Self::ImageLumaA16(strategy) => strategy.selection(),
            Self::ImageRgb16(strategy) => strategy.selection(),
            Self::ImageRgba16(strategy) => strategy.selection(),
            Self::ImageRgb32F(strategy) => strategy.selection(),
            Self::ImageRgba32F(strategy) => strategy.selection(),
        }
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        match self {
            Self::ImageLuma8(strategy) => super::luma8::ops::execute_sharpness(strategy),
            Self::ImageLumaA8(strategy) => super::luma_a8::ops::execute_sharpness(strategy),
            Self::ImageLaPremultiplied8(strategy) => {
                super::la_premultiplied8::ops::execute_sharpness(strategy)
            }
            Self::ImageRgb8(strategy) => super::rgb8::ops::execute_sharpness(strategy),
            Self::ImageRgba8(strategy) => super::rgba8::ops::execute_sharpness(strategy),
            Self::ImageRgbPremultiplied8(strategy) => {
                super::rgb_premultiplied8::ops::execute_sharpness(strategy)
            }
            Self::ImageRgbx8(strategy) => super::rgbx8::ops::execute_sharpness(strategy),
            Self::ImageCmyk8(strategy) => super::cmyk8::ops::execute_sharpness(strategy),
            Self::ImageYCbCr8(strategy) => super::ycbcr8::ops::execute_sharpness(strategy),
            Self::ImageLab8(strategy) => super::lab8::ops::execute_sharpness(strategy),
            Self::ImageHsv8(strategy) => super::hsv8::ops::execute_sharpness(strategy),
            Self::ImageI32(strategy) => super::i32::ops::execute_sharpness(strategy),
            Self::ImageF32(strategy) => super::f32::ops::execute_sharpness(strategy),
            Self::ImageI16(strategy) => super::i16::ops::execute_sharpness(strategy),
            Self::ImageI16L(strategy) => super::i16l::ops::execute_sharpness(strategy),
            Self::ImageI16B(strategy) => super::i16b::ops::execute_sharpness(strategy),
            Self::ImageI16N(strategy) => super::i16n::ops::execute_sharpness(strategy),
            Self::ImageLumaA16(strategy) => super::luma_a16::ops::execute_sharpness(strategy),
            Self::ImageRgb16(strategy) => super::rgb16::ops::execute_sharpness(strategy),
            Self::ImageRgba16(strategy) => super::rgba16::ops::execute_sharpness(strategy),
            Self::ImageRgb32F(strategy) => super::rgb32f::ops::execute_sharpness(strategy),
            Self::ImageRgba32F(strategy) => super::rgba32f::ops::execute_sharpness(strategy),
        }
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn prepare_sharpness<'a>(
    input: OperationInputs<'a>,
    factor: f64,
    context: &ExecutionContext,
) -> Result<PreparedSharpness<'a>, PilError> {
    prepare_sharpness_mode(input.image, input.facts(), factor, context)
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn prepare_sharpness_mode<'a>(
    image: &'a DynamicImage,
    facts: crate::compute::registry::support::StrategyInputs,
    factor: f64,
    context: &ExecutionContext,
) -> Result<PreparedSharpness<'a>, PilError> {
    match image {
        DynamicImage::ImageLuma8(source) => {
            super::luma8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageLuma8)
        }
        DynamicImage::ImageLumaA8(source) => {
            super::luma_a8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageLumaA8)
        }
        DynamicImage::ImageLaPremultiplied8(source) => {
            super::la_premultiplied8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageLaPremultiplied8)
        }
        DynamicImage::ImageRgb8(source) => {
            super::rgb8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgb8)
        }
        DynamicImage::ImageRgba8(source) => {
            super::rgba8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgba8)
        }
        DynamicImage::ImageRgbPremultiplied8(source) => {
            super::rgb_premultiplied8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgbPremultiplied8)
        }
        DynamicImage::ImageRgbx8(source) => {
            super::rgbx8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgbx8)
        }
        DynamicImage::ImageCmyk8(source) => {
            super::cmyk8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageCmyk8)
        }
        DynamicImage::ImageYCbCr8(source) => {
            super::ycbcr8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageYCbCr8)
        }
        DynamicImage::ImageLab8(source) => {
            super::lab8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageLab8)
        }
        DynamicImage::ImageHsv8(source) => {
            super::hsv8::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageHsv8)
        }
        DynamicImage::ImageI32(source) => {
            super::i32::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageI32)
        }
        DynamicImage::ImageF32(source) => {
            super::f32::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageF32)
        }
        DynamicImage::ImageI16(source) => {
            super::i16::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageI16)
        }
        DynamicImage::ImageI16L(source) => {
            super::i16l::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageI16L)
        }
        DynamicImage::ImageI16B(source) => {
            super::i16b::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageI16B)
        }
        DynamicImage::ImageI16N(source) => {
            super::i16n::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageI16N)
        }
        DynamicImage::ImageLumaA16(source) => {
            super::luma_a16::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageLumaA16)
        }
        DynamicImage::ImageRgb16(source) => {
            super::rgb16::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgb16)
        }
        DynamicImage::ImageRgba16(source) => {
            super::rgba16::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgba16)
        }
        DynamicImage::ImageRgb32F(source) => {
            super::rgb32f::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgb32F)
        }
        DynamicImage::ImageRgba32F(source) => {
            super::rgba32f::ops::prepare_sharpness(source, facts, factor, context)
                .map(PreparedSharpness::ImageRgba32F)
        }
        DynamicImage::One(_)
        | DynamicImage::ImagePalette8(_)
        | DynamicImage::ImagePaletteAlpha8(_) => Err(rejected_sharpness_error(image.mode())),
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
fn rejected_sharpness_error(mode: Mode) -> PilError {
    match SHARPNESS_SUPPORT.for_mode(mode) {
        ModeSupport::Rejected { reason, kind, .. } => kind.into_error(reason),
        ModeSupport::Supported { .. } => PilError::InternalError(
            "Sharpness preparation rejected a mode declared as supported".into(),
        ),
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) fn prepare_sharpness_pipeline<'a>(
    input: OperationInputs<'a>,
    operation: &'a PipelineOp,
    context: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Sharpness { factor } = operation else {
        return Err(PilError::ValueError("expected Sharpness op".into()));
    };
    prepare_sharpness(input, *factor, context)
        .map(crate::compute::registry::PreparedOperation::from_sharpness)
}

pub(super) const INPUTS: &[InputContract] = &[];

/// Exhaustive source-mode support for native Brightness.
/// I/F, I;16-family, and internal high-depth native routes are declared as
/// CoreOnly extensions because Pillow's Image.blend rejects non-u8 storage.
/// Byte Default and architecture owners use the same Pillow float32 blend
/// expression; binary right-shift fast paths apply only after float32 rounding.
/// TODO(pillow-rs#3ptb): verify all modes under Default and each declared vector
/// architecture, including architecture selection/fallback receipts in parity.
pub(crate) static SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Brightness, INPUTS, classify_mode);

/// Complete public and prepared-route support for ColorSaturation.
///
/// The public image wrapper keeps its degenerate conversion path eager for
/// other modes; `route_for_mode` exposes those composed child operations,
/// intermediate mode, and exact result or rejection stage alongside prepared
/// strategy support. The wrapper reads this intermediate mode directly.
/// TODO(pillow-rs#3ptb): verify all 25 route outcomes, prepared/default and
/// architecture/fallback receipts, child receipts, allocation faults, metadata,
/// and full-call latency in frozen CPU parity.
// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) static COLOR_SATURATION_SUPPORT: OperationSupport = OperationSupport::routed(
    OperationId::ColorSaturation,
    INPUTS,
    classify_color_saturation_route,
    COLOR_SATURATION_CHILDREN,
);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn rejected_error(mode: Mode) -> PilError {
    match SUPPORT.for_mode(mode) {
        ModeSupport::Rejected { reason, kind, .. } => kind.into_error(reason),
        ModeSupport::Supported { .. } => PilError::InternalError(
            "Brightness dispatch rejected a mode declared as supported".into(),
        ),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn rejected_color_saturation_error(mode: Mode) -> PilError {
    match COLOR_SATURATION_SUPPORT.for_mode(mode) {
        ModeSupport::Rejected { reason, kind, .. } => kind.into_error(reason),
        ModeSupport::Supported { .. } => PilError::InternalError(
            "ColorSaturation dispatch rejected a mode declared as supported".into(),
        ),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn rejected_contrast_error(mode: Mode) -> PilError {
    match CONTRAST_SUPPORT.for_mode(mode) {
        ModeSupport::Rejected { reason, kind, .. } => kind.into_error(reason),
        ModeSupport::Supported { .. } => PilError::InternalError(
            "Contrast dispatch rejected a mode declared as supported".into(),
        ),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: OperationInputs<'a>,
    factor: f64,
    context: &ExecutionContext,
) -> Result<PreparedBrightness<'a>, PilError> {
    Ok(PreparedBrightness {
        source: input.image,
        factor,
        strategy: prepare_mode(
            input.image,
            input.facts().with_brightness(factor),
            factor,
            context,
        )?,
    })
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    operation: &'a PipelineOp,
    context: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Brightness { factor } = operation else {
        return Err(PilError::ValueError("expected Brightness op".into()));
    };
    prepare(input, *factor, context)
        .map(crate::compute::registry::PreparedOperation::from_brightness)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn prepare_color_saturation<'a>(
    input: OperationInputs<'a>,
    factor: f64,
    context: &ExecutionContext,
) -> Result<PreparedColorSaturation<'a>, PilError> {
    prepare_color_saturation_mode(input.image, input.facts(), factor, context)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn prepare_color_saturation_pipeline<'a>(
    input: OperationInputs<'a>,
    operation: &'a PipelineOp,
    context: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::ColorSaturation { factor } = operation else {
        return Err(PilError::ValueError("expected ColorSaturation op".into()));
    };
    prepare_color_saturation(input, *factor, context)
        .map(crate::compute::registry::PreparedOperation::from_color_saturation)
}

pub(crate) use super::helpers::contrast_route::{CONTRAST_SUPPORT, prepare_contrast_pipeline};
