//! YCbCr8 source-mode support and architecture selection for Convert.

crate::compute::pool_cpu::ops::color::helpers::convert::binary::declare_mode_strategy_avx512f!(
    crate::raster::RgbImage,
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
use crate::raster::{DynamicImage, Mode, RgbImage};

const TARGETS: &[Mode] = &[
    Mode::One,
    Mode::ImageLuma8,
    Mode::ImageLumaA8,
    Mode::ImagePalette8,
    Mode::ImagePaletteAlpha8,
    Mode::ImageI16,
    Mode::ImageI16L,
    Mode::ImageI16B,
    Mode::ImageI16N,
    Mode::ImageRgb8,
    Mode::ImageRgbx8,
    Mode::ImageLaPremultiplied8,
    Mode::ImageRgbPremultiplied8,
    Mode::ImageLab8,
    Mode::ImageRgba8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageHsv8,
    Mode::ImageI32,
    Mode::ImageF32,
];
// Direct-vector candidates use exact YCbCr table gathers, numeric lanes, or
// the shared RGB-to-HSV lane kernel. L/LA copies, palette quantization, and
// LAB conversion stay on Default until a mode-specific full-call gain exists.
const CORE_ONLY_TARGETS: &[Mode] = &[];
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: TARGETS,
    core_only_targets: CORE_ONLY_TARGETS,
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImageYCbCr8,
    OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-11; matrix=source-reconciled; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 14] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageRgba8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageRgbx8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageCmyk8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageRgbPremultiplied8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageI32,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageF32,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageRgb8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageHsv8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageLaPremultiplied8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16L,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16B,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageYCbCr8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16N,
        },
    ),
];

// Source support/guard/dispatch ownership was crosschecked on 2026-12-15.
// TODO(pillow-rs#3ptb): verify target outputs and fault contracts against
// Default and Pillow, capture native/fallback receipts, and benchmark full
// calls; retain only measured gains.
// Default remains the deliberate strategy for L, LA, P, PA, LAB, and identity.

// Target-One and the declared four-byte and RGB24 outputs select distinct
// AVX-512F strategies; every other target retains serial Default.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let mut output = match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertFourByteAvx512F {
                    target_mode: target,
                    source_bytes_per_pixel: 3,
                }) =>
        {
            match target {
                Mode::ImageI32 | Mode::ImageF32 => {
                    super::avx512f::numeric::execute(source, target, selection)
                }
                Mode::ImageRgba8
                | Mode::ImageRgbx8
                | Mode::ImageCmyk8
                | Mode::ImageRgbPremultiplied8 => {
                    super::avx512f::four_byte::execute(source, target, selection)
                }
                _ => Err(PilError::InternalError(
                    "Convert selected an undeclared YCbCr four-byte target".into(),
                )),
            }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertRgb24Avx512F {
                    target_mode: target,
                }) =>
        {
            match target {
                Mode::ImageRgb8 => super::avx512f::rgb24::execute(source, selection),
                Mode::ImageHsv8 => super::avx512f::hsv::execute(source, selection),
                Mode::ImageLaPremultiplied8
                | Mode::ImageI16
                | Mode::ImageI16L
                | Mode::ImageI16B
                | Mode::ImageI16N => super::avx512f::numeric::execute(source, target, selection),
                _ => Err(PilError::InternalError(
                    "Convert selected an undeclared YCbCr RGB24 target".into(),
                )),
            }
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared YCbCr8 architecture".into(),
        )),
    }?;
    super::super::helpers::convert::physical_lanes::preserve_compact_rgb_lane(
        source,
        target,
        &mut output,
    )?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbImage,
    target: Mode,
    dither: Option<DitherMethod>,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target, dither)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared YCbCr palette architecture".into(),
        )),
    }
}
