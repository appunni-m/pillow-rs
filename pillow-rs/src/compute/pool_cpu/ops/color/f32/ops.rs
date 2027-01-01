//! F32 source-mode support and architecture selection for Convert.

crate::compute::pool_cpu::ops::color::helpers::convert::binary::declare_mode_strategy_avx512f!(
    crate::raster::RgbaImage,
    super::default::convert_impl::execute_binary,
    super::avx512f::convert_impl::execute_binary
);

use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, InputContract, ModeSupport, OperationId, StrategyGuard,
        StrategySelection,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

// Pillow's F mode has L as its base mode. Public Image.convert retries a
// missing direct F target through L; this owner fuses that normalization with
// each final target write. F→I remains a direct conversion.
// TODO(pillow-rs#3ptb): verify every F source/target pair, dither behavior,
// output mode, wrapper metadata, and rejection order in the frozen CPU matrix.
// F-to-L/P/LAB, RGB/YCbCr/HSV, CMYK/I/RGBA/RGBX, and LA/PA/I;16 have exact
// AVX-512F strategies.
// AVX-512F RGB/YCbCr/HSV candidates vectorize the float-to-byte projection and
// pack exact triplets in Rust; retain them only if complete-call latency wins.
// F-to-LAB gathers a cached table built by the canonical tetrahedral RGB-to-LAB
// converter; retain it only if complete-call latency wins.
// This direct LAB strategy serves typed `PipelineOp::Convert` execution.
// `Image::convert(LAB)` uses its declared F32→RGBA→ConvertLab wrapper route;
// keep those wrapper and direct-pipeline cases distinct in parity receipts.
// TODO(pillow-rs#3ptb): verify all 256 gray bytes, NaN/infinity/clamp inputs,
// 16/17-pixel vector/tail boundaries, selected/fallback receipts, and latency.
// No-dither F-to-One has a separate threshold route.
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: super::super::ops::SCALAR_TARGETS,
    core_only_targets: &[],
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImageF32,
    crate::compute::registry::support::OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-15; matrix=source-reconciled; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 19] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Neon,
        cfg!(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        )),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetModeNonEmpty(Mode::ImageLuma8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Neon,
        cfg!(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        )),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetModeNonEmpty(Mode::ImageI32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 4,
        },
    ),
    avx512f_byte_projection_target(Mode::ImageLuma8),
    avx512f_byte_projection_target(Mode::ImagePalette8),
    avx512f_byte_projection_target(Mode::ImageRgb8),
    avx512f_byte_projection_target(Mode::ImageYCbCr8),
    avx512f_byte_projection_target(Mode::ImageHsv8),
    avx512f_lab_target(),
    avx512f_four_byte_target(Mode::ImageCmyk8),
    avx512f_four_byte_target(Mode::ImageI32),
    avx512f_four_byte_target(Mode::ImageRgba8),
    avx512f_four_byte_target(Mode::ImageRgbx8),
    avx512f_packed16_target(Mode::ImageI16),
    avx512f_packed16_target(Mode::ImageI16L),
    avx512f_packed16_target(Mode::ImageI16B),
    avx512f_packed16_target(Mode::ImageI16N),
    avx512f_packed16_target(Mode::ImageLumaA8),
    avx512f_packed16_target(Mode::ImagePaletteAlpha8),
];

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn avx512f_four_byte_target(target_mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode,
            source_bytes_per_pixel: 4,
        },
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn avx512f_byte_projection_target(target_mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertF32ByteProjectionAvx512F { target_mode },
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn avx512f_lab_target() -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertF32LabAvx512F,
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn avx512f_packed16_target(target_mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertF32Packed16Avx512F { target_mode },
    )
}

// VERIFY: source=reviewed@2027-01-02/neon-f-i-l; parity=pass@2027-01-02/native-f-i-l; benchmark=pass@2027-01-02/arm64-f-i-l-focused
pub(crate) fn execute(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ))]
        Architecture::Neon if target == Mode::ImageI32 => super::neon::convert_impl::to_i32(source),
        #[cfg(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ))]
        Architecture::Neon if target == Mode::ImageLuma8 => {
            crate::compute::pool_cpu::ops::grayscale::f32::neon::grayscale_impl::execute_with_path(
                source,
                "neon-f32-convert-to-luma",
            )
            .map(DynamicImage::ImageLuma8)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertF32ByteProjectionAvx512F {
                    target_mode: target,
                })
                && matches!(
                    target,
                    Mode::ImageLuma8
                        | Mode::ImagePalette8
                        | Mode::ImageRgb8
                        | Mode::ImageYCbCr8
                        | Mode::ImageHsv8
                ) =>
        {
            match target {
                Mode::ImageLuma8 | Mode::ImagePalette8 => {
                    super::avx512f::convert_impl::execute_byte_projection(source, target, selection)
                }
                Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageHsv8 => {
                    super::avx512f::convert_impl::execute_three_byte(source, target, selection)
                }
                _ => unreachable!("byte projection strategy received another target"),
            }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F if selection.guard == StrategyGuard::ConvertF32LabAvx512F => {
            super::avx512f::convert_impl::execute_lab(source, selection)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(
                selection.guard,
                StrategyGuard::ConvertFourByteAvx512F { .. }
            ) =>
        {
            super::avx512f::convert_impl::execute_four_byte(source, target, selection)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(
                selection.guard,
                StrategyGuard::ConvertF32Packed16Avx512F { .. }
            ) =>
        {
            super::avx512f::convert_impl::execute_packed16(source, target, selection)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared F architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) =>
        {
            let image = execute(source, target, selection)?;
            let wrapper_metadata = match target {
                Mode::ImagePalette8 => super::super::ops::ConvertWrapperMetadata::Drop,
                Mode::ImagePaletteAlpha8 => super::super::ops::ConvertWrapperMetadata::ExifOnly,
                _ => unreachable!("palette architecture received another mode"),
            };
            Ok(super::super::ops::PreparedConvertOutput {
                image,
                palette: Some(
                    crate::compute::pool_cpu::helpers::quantization::identity_grayscale_palette()?,
                ),
                palette_alpha: None,
                wrapper_metadata: Some(wrapper_metadata),
            })
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared F palette architecture".into(),
        )),
    }
}
