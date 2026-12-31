//! La source-mode support and architecture selection for Convert.

use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
        StrategySelection,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode};

const SSE2_AVAILABLE: bool = cfg!(any(
    target_arch = "x86_64",
    all(target_arch = "x86", target_feature = "sse2")
));

// TODO(pillow-rs#3ptb): freeze AVX-512F La-to-LA parity for alpha 0, 255,
// intermediate alpha, scalar tails, and Default fallback, then compare complete
// calls with Default/SSE2 before retaining the candidate.
// TODO(pillow-rs#3ptb): freeze La-to-LA and core-only La-to-LAB output/fault
// contracts plus architecture and fallback receipts for all declared routes.
// TODO(pillow-rs#3ptb): verify that SSE2/NEON/Wasm `wide` unpremultiplication
// stays within the requested ISA when builds enable broader target features.
// VERIFY: source=reviewed@2026-12-15; matrix=source-reconciled; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 4] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageLaPremultiplied8,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86_64", target_arch = "x86")),
        &[Architecture::Avx512F],
        StrategyGuard::ConvertTargetPixelsAvx512F {
            target_mode: Mode::ImageLumaA8,
            source_bytes_per_pixel: 2,
            minimum_pixels: 16,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageLaPremultiplied8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetModeNonEmpty(Mode::ImageLumaA8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageLaPremultiplied8,
        Architecture::Neon,
        cfg!(all(target_arch = "aarch64", target_feature = "neon")),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetModeNonEmpty(Mode::ImageLumaA8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageLaPremultiplied8,
        Architecture::WasmSimd128,
        cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetModeNonEmpty(Mode::ImageLumaA8),
    ),
];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImageLaPremultiplied8,
    OutputModeRule::ByTargetMode,
    super::super::ops::LA_PREMULTIPLIED_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayAlphaImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => super::avx512f::convert_impl::execute(source, target, selection),
        #[cfg(any(
            target_arch = "x86_64",
            all(target_arch = "x86", target_feature = "sse2")
        ))]
        Architecture::Sse2 => super::sse2::convert_impl::execute(source, target),
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        Architecture::Neon => super::neon::convert_impl::execute(source, target),
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Architecture::WasmSimd128 => super::wasm_simd128::convert_impl::execute(source, target),
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared La architecture".into(),
        )),
    }
}
