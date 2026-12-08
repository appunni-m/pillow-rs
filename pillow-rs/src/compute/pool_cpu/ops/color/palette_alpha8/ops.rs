//! PA source-mode support and architecture selection for Convert.

use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
        PaletteInput, StrategyGuard, StrategySelection,
    },
};
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode};

const TARGETS: &[Mode] = &[
    Mode::ImagePaletteAlpha8,
    Mode::ImageLaPremultiplied8,
    Mode::ImageRgbPremultiplied8,
    Mode::One,
    Mode::ImageLuma8,
    Mode::ImageLumaA8,
    Mode::ImageI16,
    Mode::ImageI16L,
    Mode::ImageI16B,
    Mode::ImageI16N,
    Mode::ImagePalette8,
    Mode::ImageRgb8,
    Mode::ImageRgba8,
    Mode::ImageRgbx8,
    Mode::ImageLab8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageHsv8,
    Mode::ImageI32,
    Mode::ImageF32,
];
// TODO(pillow-rs#3ptb): verify no-palette identity versus non-identity errors,
// every PA target's samples/metadata/auxiliary lanes, and One cases where
// varied per-pixel alpha is ignored by the palette-color threshold.
const INPUTS: &[InputContract] = &[
    InputContract::RequiredPaletteMetadata,
    InputContract::ConvertTarget {
        targets: TARGETS,
        core_only_targets: &[],
        core_only_reason: None,
        rejection_reason: "image has wrong mode",
    },
];

const ARCHITECTURES: [ImplementationSupport; 1] = [ImplementationSupport::cpu(
    OperationId::Convert,
    Mode::ImagePaletteAlpha8,
    Architecture::Avx512F,
    cfg!(any(target_arch = "x86", target_arch = "x86_64")),
    &[Architecture::Avx512F],
    StrategyGuard::ConvertBinaryAvx512F {
        source_bytes_per_pixel: 2,
    },
)];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImagePaletteAlpha8,
    OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn execute_binary(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
    _dither: Option<&DitherMethod>,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute_binary(source, palette),
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        Architecture::Avx512F
            if _dither.is_some_and(|method| matches!(method, DitherMethod::None)) =>
        {
            super::avx512f::convert_impl::execute_binary(source, palette, selection)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared binary architecture".into(),
        )),
    }
}

pub(crate) fn execute(
    source: &GrayAlphaImage,
    palette: PaletteInput<'_>,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, palette, target),
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared PA architecture".into(),
        )),
    }
}

pub(crate) fn execute_palette_target(
    source: &GrayAlphaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared PA palette architecture".into(),
        )),
    }
}
