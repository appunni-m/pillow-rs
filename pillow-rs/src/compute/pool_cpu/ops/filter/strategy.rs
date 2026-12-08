//! Exact-mode strategy composition for CPU filters.

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{ModeSupport, OperationId, StrategySelection};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

/// Binds each exact raster identity to its Filter support and execution owner.
#[derive(Clone, Copy)]
pub(super) enum FilterModeStrategy {
    One,
    Luma8,
    LumaA8,
    LaPremultiplied8,
    Palette8,
    PaletteAlpha8,
    Rgb8,
    Rgba8,
    RgbPremultiplied8,
    Rgbx8,
    Cmyk8,
    Ycbcr8,
    Lab8,
    Hsv8,
    I32,
    F32,
    I16,
    I16L,
    I16B,
    I16N,
    LumaA16,
    Rgb16,
    Rgba16,
    Rgb32F,
    Rgba32F,
}

impl FilterModeStrategy {
    /// Resolve the exact mode once before support assessment and preparation.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) const fn for_mode(mode: Mode) -> Self {
        match mode {
            Mode::One => Self::One,
            Mode::ImageLuma8 => Self::Luma8,
            Mode::ImageLumaA8 => Self::LumaA8,
            Mode::ImageLaPremultiplied8 => Self::LaPremultiplied8,
            Mode::ImagePalette8 => Self::Palette8,
            Mode::ImagePaletteAlpha8 => Self::PaletteAlpha8,
            Mode::ImageRgb8 => Self::Rgb8,
            Mode::ImageRgba8 => Self::Rgba8,
            Mode::ImageRgbPremultiplied8 => Self::RgbPremultiplied8,
            Mode::ImageRgbx8 => Self::Rgbx8,
            Mode::ImageCmyk8 => Self::Cmyk8,
            Mode::ImageYCbCr8 => Self::Ycbcr8,
            Mode::ImageLab8 => Self::Lab8,
            Mode::ImageHsv8 => Self::Hsv8,
            Mode::ImageI32 => Self::I32,
            Mode::ImageF32 => Self::F32,
            Mode::ImageI16 => Self::I16,
            Mode::ImageI16L => Self::I16L,
            Mode::ImageI16B => Self::I16B,
            Mode::ImageI16N => Self::I16N,
            Mode::ImageLumaA16 => Self::LumaA16,
            Mode::ImageRgb16 => Self::Rgb16,
            Mode::ImageRgba16 => Self::Rgba16,
            Mode::ImageRgb32F => Self::Rgb32F,
            Mode::ImageRgba32F => Self::Rgba32F,
        }
    }

    /// Return the source mode represented by this concrete strategy.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) const fn mode(self) -> Mode {
        match self {
            Self::One => Mode::One,
            Self::Luma8 => Mode::ImageLuma8,
            Self::LumaA8 => Mode::ImageLumaA8,
            Self::LaPremultiplied8 => Mode::ImageLaPremultiplied8,
            Self::Palette8 => Mode::ImagePalette8,
            Self::PaletteAlpha8 => Mode::ImagePaletteAlpha8,
            Self::Rgb8 => Mode::ImageRgb8,
            Self::Rgba8 => Mode::ImageRgba8,
            Self::RgbPremultiplied8 => Mode::ImageRgbPremultiplied8,
            Self::Rgbx8 => Mode::ImageRgbx8,
            Self::Cmyk8 => Mode::ImageCmyk8,
            Self::Ycbcr8 => Mode::ImageYCbCr8,
            Self::Lab8 => Mode::ImageLab8,
            Self::Hsv8 => Mode::ImageHsv8,
            Self::I32 => Mode::ImageI32,
            Self::F32 => Mode::ImageF32,
            Self::I16 => Mode::ImageI16,
            Self::I16L => Mode::ImageI16L,
            Self::I16B => Mode::ImageI16B,
            Self::I16N => Mode::ImageI16N,
            Self::LumaA16 => Mode::ImageLumaA16,
            Self::Rgb16 => Mode::ImageRgb16,
            Self::Rgba16 => Mode::ImageRgba16,
            Self::Rgb32F => Mode::ImageRgb32F,
            Self::Rgba32F => Mode::ImageRgba32F,
        }
    }

    /// Resolve support through the owner that also executes this mode.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn support(self, operation: OperationId) -> ModeSupport {
        if operation == OperationId::ModeFilter {
            return self.mode_filter_support();
        }
        if operation == OperationId::ImagingCorePaletteRankFilter {
            return self.imaging_core_palette_rank_filter_support();
        }
        match self {
            Self::One => super::one::ops::support(operation),
            Self::Luma8 => super::luma8::ops::support(operation),
            Self::LumaA8 => super::luma_a8::ops::support(operation),
            Self::LaPremultiplied8 => super::la_premultiplied8::ops::support(operation),
            Self::Palette8 => super::ops::rejected(self.mode(), super::ops::PALETTE_MODE),
            Self::PaletteAlpha8 => super::palette_alpha8::ops::support(operation),
            Self::Rgb8 => super::rgb8::ops::support(operation),
            Self::Rgba8 => super::rgba8::ops::support(operation),
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::support(operation),
            Self::Rgbx8 => super::rgbx8::ops::support(operation),
            Self::Cmyk8 => super::cmyk8::ops::support(operation),
            Self::Ycbcr8 => super::ycbcr8::ops::support(operation),
            Self::Lab8 => super::lab8::ops::support(operation),
            Self::Hsv8 => super::hsv8::ops::support(operation),
            Self::I32 => super::i32::ops::support(operation),
            Self::F32 => super::f32::ops::support(operation),
            Self::I16 => super::i16::ops::support(operation),
            Self::I16L => super::i16l::ops::support(operation),
            Self::I16B => super::i16b::ops::support(operation),
            Self::I16N => super::i16n::ops::support(operation),
            Self::LumaA16 | Self::Rgb16 | Self::Rgba16 | Self::Rgb32F | Self::Rgba32F => {
                super::ops::rejected(self.mode(), super::ops::INTERNAL_MODE)
            }
        }
    }

    /// Declare the private ImagingCore palette rank filter's P-only contract.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn imaging_core_palette_rank_filter_support(self) -> ModeSupport {
        match self {
            Self::Palette8 => super::palette8::ops::imaging_core_rank_filter_support(),
            _ => super::ops::rejected(
                self.mode(),
                "private ImagingCore palette rank filter requires P mode",
            ),
        }
    }

    /// Declare the exact public ModeFilter contract for this mode.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn mode_filter_support(self) -> ModeSupport {
        match self {
            Self::One => super::one::ops::mode_filter_support(),
            Self::Luma8 => super::luma8::ops::mode_filter_support(),
            Self::LumaA8 => super::luma_a8::ops::mode_filter_support(),
            Self::LaPremultiplied8 => super::la_premultiplied8::ops::mode_filter_support(),
            Self::Palette8 => super::palette8::ops::mode_filter_support(),
            Self::PaletteAlpha8 => super::palette_alpha8::ops::mode_filter_support(),
            Self::Rgb8 => super::rgb8::ops::mode_filter_support(),
            Self::Rgba8 => super::rgba8::ops::mode_filter_support(),
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::mode_filter_support(),
            Self::Rgbx8 => super::rgbx8::ops::mode_filter_support(),
            Self::Cmyk8 => super::cmyk8::ops::mode_filter_support(),
            Self::Ycbcr8 => super::ycbcr8::ops::mode_filter_support(),
            Self::Lab8 => super::lab8::ops::mode_filter_support(),
            Self::Hsv8 => super::hsv8::ops::mode_filter_support(),
            _ => super::ops::rejected(self.mode(), super::ops::WRONG_UNSHARP_MODE),
        }
    }

    /// Declare the direct UnsharpMask blend contract for this mode.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn unsharp_support(self) -> ModeSupport {
        match self {
            Self::Rgb8 => super::rgb8::ops::unsharp_mask_support(),
            Self::Luma8
            | Self::LumaA8
            | Self::LaPremultiplied8
            | Self::Rgba8
            | Self::RgbPremultiplied8
            | Self::Rgbx8
            | Self::Cmyk8 => ModeSupport::serial(
                OperationId::UnsharpMask,
                self.mode(),
                super::ops::UNSHARP_INPUTS,
            ),
            _ => super::ops::rejected(self.mode(), super::ops::WRONG_UNSHARP_MODE),
        }
    }

    /// Execute the prepared UnsharpMask blend through its admitted mode owner.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn execute_unsharp_blend(
        self,
        selection: &StrategySelection,
        original: &[u8],
        blurred_output: &mut [u8],
        percent: i32,
        threshold: i32,
    ) -> Result<(), PilError> {
        if selection.implementation.architecture != crate::compute::Architecture::Default {
            if !matches!(self, Self::Rgb8) {
                return Err(PilError::InternalError(
                    "UnsharpMask selected an architecture outside RGB mode".into(),
                ));
            }
            if super::rgb8::ops::execute_unsharp_blend(
                selection,
                original,
                blurred_output,
                threshold,
            ) {
                return Ok(());
            }
        }
        super::helpers::blend_unsharp_native_bytes(original, blurred_output, percent, threshold)
    }

    /// Execute a prepared filter through this mode's implementation owner.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn execute(
        self,
        image: &DynamicImage,
        request: super::ops::FilterRequest,
        selection: &StrategySelection,
        context: &ExecutionContext,
    ) -> Result<DynamicImage, PilError> {
        match self {
            Self::One => super::one::ops::execute(image, request, selection),
            Self::Luma8 => super::luma8::ops::execute(image, request, selection),
            Self::LumaA8 => super::luma_a8::ops::execute(image, request, selection),
            Self::LaPremultiplied8 => {
                super::la_premultiplied8::ops::execute(image, request, selection)
            }
            Self::PaletteAlpha8 => super::palette_alpha8::ops::execute(image, request, selection),
            Self::Rgb8 => super::rgb8::ops::execute(image, request, selection),
            Self::Rgba8 => super::rgba8::ops::execute(image, request, selection, context),
            Self::RgbPremultiplied8 => {
                super::rgb_premultiplied8::ops::execute(image, request, selection)
            }
            Self::Rgbx8 => super::rgbx8::ops::execute(image, request, selection),
            Self::Cmyk8 => super::cmyk8::ops::execute(image, request, selection),
            Self::Ycbcr8 => super::ycbcr8::ops::execute(image, request, selection),
            Self::Lab8 => super::lab8::ops::execute(image, request, selection),
            Self::Hsv8 => super::hsv8::ops::execute(image, request, selection),
            Self::I32 => super::i32::ops::execute(image, request, selection),
            Self::F32 => super::f32::ops::execute(image, request, selection),
            Self::I16 => super::i16::ops::execute(image, request, selection),
            Self::I16L => super::i16l::ops::execute(image, request, selection),
            Self::I16B => super::i16b::ops::execute(image, request, selection),
            Self::I16N => super::i16n::ops::execute(image, request, selection),
            Self::Palette8
            | Self::LumaA16
            | Self::Rgb16
            | Self::Rgba16
            | Self::Rgb32F
            | Self::Rgba32F => Err(PilError::InternalError(
                "rejected raster mode reached prepared filter execution".into(),
            )),
        }
    }

    /// Execute the architecture-selected blur through its exact mode owner.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn execute_architecture_blur(
        self,
        image: &DynamicImage,
        request: super::ops::FilterRequest,
        selection: &StrategySelection,
        context: &ExecutionContext,
    ) -> Result<DynamicImage, PilError> {
        match self {
            Self::Luma8 => {
                super::luma8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::LumaA8 => {
                super::luma_a8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::Rgb8 => {
                super::rgb8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::Rgba8 => {
                super::rgba8::ops::execute_architecture_blur(image, request, selection, context)
            }
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::execute_architecture_blur(
                image, request, selection, context,
            ),
            Self::Rgbx8 => {
                super::rgbx8::ops::execute_architecture_blur(image, request, selection, context)
            }
            _ => Err(PilError::InternalError(
                "native-byte blur selected an architecture outside its exact mode owners".into(),
            )),
        }
    }

    /// Execute ModeFilter through the same mode owner that declares support.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(super) fn execute_mode_filter(
        self,
        image: &DynamicImage,
        size: u32,
    ) -> Result<DynamicImage, PilError> {
        match self {
            Self::One => super::one::ops::execute_mode_filter(image, size),
            Self::Luma8 => super::luma8::ops::execute_mode_filter(image, size),
            Self::LumaA8 => super::luma_a8::ops::execute_mode_filter(image, size),
            Self::LaPremultiplied8 => {
                super::la_premultiplied8::ops::execute_mode_filter(image, size)
            }
            Self::Palette8 => super::palette8::ops::execute_mode_filter(image, size),
            Self::PaletteAlpha8 => super::palette_alpha8::ops::execute_mode_filter(image, size),
            Self::Rgb8 => super::rgb8::ops::execute_mode_filter(image, size),
            Self::Rgba8 => super::rgba8::ops::execute_mode_filter(image, size),
            Self::RgbPremultiplied8 => {
                super::rgb_premultiplied8::ops::execute_mode_filter(image, size)
            }
            Self::Rgbx8 => super::rgbx8::ops::execute_mode_filter(image, size),
            Self::Cmyk8 => super::cmyk8::ops::execute_mode_filter(image, size),
            Self::Ycbcr8 => super::ycbcr8::ops::execute_mode_filter(image, size),
            Self::Lab8 => super::lab8::ops::execute_mode_filter(image, size),
            Self::Hsv8 => super::hsv8::ops::execute_mode_filter(image, size),
            _ => Err(PilError::InternalError(
                "rejected raster mode reached prepared ModeFilter execution".into(),
            )),
        }
    }
}
