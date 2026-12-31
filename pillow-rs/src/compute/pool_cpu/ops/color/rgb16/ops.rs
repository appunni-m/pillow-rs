//! Internal RGB16 support and architecture selection for Convert.

crate::compute::pool_cpu::ops::color::helpers::convert::binary::declare_mode_strategy_avx512f!(
    crate::raster::ImageBuffer<crate::raster::Rgb<u16>, Vec<u16>>,
    super::default::convert_impl::execute_binary,
    super::avx512f::convert_impl::execute_binary
);

use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
        StrategyGuard, StrategySelection,
    },
};
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, ImageBuffer, Mode, Rgb};

type Source = ImageBuffer<Rgb<u16>, Vec<u16>>;

const TARGETS: &[Mode] = &[
    Mode::ImageRgb16,
    Mode::ImageLumaA16,
    Mode::ImageRgba16,
    Mode::ImageRgb32F,
    Mode::ImageRgba32F,
    Mode::One,
    Mode::ImageLaPremultiplied8,
    Mode::ImageRgbPremultiplied8,
    Mode::ImageLuma8,
    Mode::ImageLumaA8,
    Mode::ImageRgb8,
    Mode::ImageRgba8,
    Mode::ImageRgbx8,
    Mode::ImagePalette8,
    Mode::ImagePaletteAlpha8,
    Mode::ImageI16,
    Mode::ImageI16L,
    Mode::ImageI16B,
    Mode::ImageI16N,
    Mode::ImageLab8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageHsv8,
    Mode::ImageI32,
    Mode::ImageF32,
];
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: TARGETS,
    core_only_targets: &[],
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

// TODO(pillow-rs#3ptb): freeze RGB16-to-RGB32F exact-mode parity, including
// zero, maximum, vector-boundary, and scalar-tail samples; retain this route
// only if complete-call timing beats Default.
// VERIFY: source=reviewed@2026-12-15; matrix=source-reconciled; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 2] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb16,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertTargetPixelsAvx512F {
            target_mode: Mode::ImageRgb32F,
            source_bytes_per_pixel: 6,
            minimum_pixels: 16,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb16,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 6,
        },
    ),
];

// NO_PILLOW_SUPPORT: RGB16 and direct cross-high-depth conversions are core-only.
// VERIFY: source=reviewed@2026-12-15; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu_core_only(
    OperationId::Convert,
    Mode::ImageRgb16,
    OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
    "native conversion support for an internal raster mode",
);

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &Source,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        Architecture::Avx512F => {
            super::avx512f::convert_impl::execute_rgb32f(source, target, selection)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared RGB16 architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &Source,
    target: Mode,
    dither: Option<DitherMethod>,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target, dither)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared RGB16 palette architecture".into(),
        )),
    }
}
