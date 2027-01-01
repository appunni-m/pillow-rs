//! I32 source-mode support and architecture selection for Convert.

crate::compute::pool_cpu::ops::color::helpers::convert::binary::declare_mode_strategy_avx512f!(
    crate::raster::RgbaImage,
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
use crate::raster::{DynamicImage, Mode, RgbaImage};

// The declared I source/target row includes Pillow's L-derived results where
// a direct I converter is absent. I;16 targets retain their full unsigned
// 16-bit range; the selected identity determines the byte order.
const ARCHITECTURES: [ImplementationSupport; 2] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageI32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 4,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageI32,
        Architecture::Neon,
        cfg!(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        )),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetModeNonEmpty(Mode::ImageF32),
    ),
];
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: super::super::ops::SCALAR_TARGETS,
    core_only_targets: &[],
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

// VERIFY: source=reviewed@2026-12-11; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImageI32,
    crate::compute::registry::support::OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) const CONVERT_TRANSPARENT_SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::ConvertTransparent,
    Mode::ImageI32,
    OutputModeRule::ByTargetMode,
    super::super::ops::TRANSPARENT_I32_INPUTS,
    &[],
);

// VERIFY: source=reviewed@2027-01-02/neon-i-f; parity=pass@2027-01-02/native-i-f; benchmark=pass@2027-01-02/arm64-i-f-focused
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
        Architecture::Neon if target == Mode::ImageF32 => super::neon::convert_impl::to_f32(source),
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared I architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute_transparent(
    source: &RgbaImage,
    target: Mode,
    key: [u8; 3],
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_transparent_impl::execute(source, target, key)
        }
        _ => Err(PilError::InternalError(
            "ConvertTransparent selected an undeclared I architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared I palette architecture".into(),
        )),
    }
}
