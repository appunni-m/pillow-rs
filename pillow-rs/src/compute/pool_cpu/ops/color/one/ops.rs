//! Bilevel source-mode support and architecture-specific Convert strategies.

crate::compute::pool_cpu::ops::color::helpers::convert::binary::declare_mode_strategy!(
    crate::raster::GrayImage,
    super::default::convert_impl::execute_binary
);

use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
        StrategyGuard, StrategySelection,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};

const SSE2_AVAILABLE: bool = cfg!(any(
    target_arch = "x86_64",
    all(target_arch = "x86", target_feature = "sse2")
));

macro_rules! architecture_catalog {
    (
        $mode:ident,
        singles [$($single:expr),* $(,)?],
        groups [
            $(
                $guard:ident, $architecture:ident, $available:expr, $requirements:expr;
                [$($target:ident),+ $(,)?]
            ),+ $(,)?
        ]
    ) => {
        [
            $($single,)*
            $(
                $(
                    ImplementationSupport::cpu(
                        OperationId::Convert,
                        Mode::$mode,
                        Architecture::$architecture,
                        $available,
                        $requirements,
                        StrategyGuard::$guard(Mode::$target),
                    ),
                )+
            )+
        ]
    };
}

// VERIFY: source=reviewed@2026-12-11; matrix=source-reconciled; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 16] = architecture_catalog!(
    One,
    singles [],
    groups [
        ConvertTargetModeNonEmpty, Avx512F, cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F]; [ImageI16, ImageI16L, ImageI16B, ImageI16N],
        ConvertTargetMode, Sse2, SSE2_AVAILABLE, &[Architecture::Sse2];
        [ImageI16, ImageI16L, ImageI16B, ImageI16N],
        ConvertTargetMode, Neon, cfg!(all(target_arch = "aarch64", target_feature = "neon")),
        &[Architecture::Neon]; [ImageI16, ImageI16L, ImageI16B, ImageI16N],
        ConvertTargetMode, WasmSimd128, cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
        &[Architecture::WasmSimd128]; [ImageI16, ImageI16L, ImageI16B, ImageI16N],
    ]
);

// The `1` mode uses expanded 0/255 samples; this exact One-mode owner writes
// each declared final target directly from those bytes.
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: super::super::ops::LUMA_TARGETS,
    core_only_targets: &[],
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

// VERIFY: source=reviewed@2026-12-11; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::One,
    OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) const CONVERT_TRANSPARENT_SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::ConvertTransparent,
    Mode::One,
    OutputModeRule::ByTargetMode,
    super::super::ops::TRANSPARENT_GRAY_BYTE_INPUTS,
    &[],
);

// TODO(pillow-rs#3ptb): measure One-to-I;16 AVX-512F against Default and the
// existing architecture strategies; retain the route only if full-call results justify it.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        Architecture::Avx512F if is_luma16_target(target) => {
            super::avx512f::convert_impl::execute(source, target, selection)
        }
        #[cfg(any(
            target_arch = "x86_64",
            all(target_arch = "x86", target_feature = "sse2")
        ))]
        Architecture::Sse2 if is_luma16_target(target) => {
            super::sse2::convert_impl::execute(source, target)
        }
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        Architecture::Neon if is_luma16_target(target) => {
            super::neon::convert_impl::execute(source, target)
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Architecture::WasmSimd128 if is_luma16_target(target) => {
            super::wasm_simd128::convert_impl::execute(source, target)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared One architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-08; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute_transparent(
    source: &GrayImage,
    target: Mode,
    key: [u8; 3],
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_transparent_impl::execute(source, target, key)
        }
        _ => Err(PilError::InternalError(
            "ConvertTransparent selected an undeclared One architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &GrayImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared One palette architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(super) fn is_luma16_target(target: Mode) -> bool {
    matches!(
        target,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
    )
}
