//! Exact YCbCr Color3DLut support, including its core-only native strategy.

#[cfg(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx2"
    ),
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ),
    all(target_arch = "aarch64", target_feature = "neon"),
    all(target_arch = "wasm32", target_feature = "simd128")
))]
use crate::compute::registry::support::StrategyGuard;
use crate::compute::{
    Architecture, ExecutionContext,
    registry::support::{ImplementationSupport, ModeSupport, OperationId, OutputModeRule},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

// NO_PILLOW_SUPPORT: Color3DLut applies the table to native YCbCr channel values;
// Pillow defines source-mode behavior only for RGB, RGBA, and CMYK.
const SOURCE_MODE: Mode = Mode::ImageYCbCr8;
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2",
    not(target_feature = "avx2")
))]
const SSE2_SUPPORT: ImplementationSupport = ImplementationSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    Architecture::Sse2,
    true,
    &[Architecture::Sse2],
    StrategyGuard::Color3DLutVector { source_channels: 3 },
);

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "avx2"
))]
const AVX2_SUPPORT: ImplementationSupport = ImplementationSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    Architecture::Avx2,
    true,
    &[Architecture::Avx2],
    StrategyGuard::Color3DLutVector { source_channels: 3 },
);

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
const NEON_SUPPORT: ImplementationSupport = ImplementationSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    Architecture::Neon,
    true,
    &[Architecture::Neon],
    StrategyGuard::Color3DLutVector { source_channels: 3 },
);

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
const WASM_SIMD128_SUPPORT: ImplementationSupport = ImplementationSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    Architecture::WasmSimd128,
    true,
    &[Architecture::WasmSimd128],
    StrategyGuard::Color3DLutVector { source_channels: 3 },
);

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2",
    not(target_feature = "avx2")
))]
const ARCHITECTURES: &[ImplementationSupport] = &[SSE2_SUPPORT];
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "avx2"
))]
const ARCHITECTURES: &[ImplementationSupport] = &[AVX2_SUPPORT];
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
const ARCHITECTURES: &[ImplementationSupport] = &[NEON_SUPPORT];
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
const ARCHITECTURES: &[ImplementationSupport] = &[WASM_SIMD128_SUPPORT];
#[cfg(not(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2",
        not(target_feature = "avx2")
    ),
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx2"
    ),
    all(target_arch = "aarch64", target_feature = "neon"),
    all(target_arch = "wasm32", target_feature = "simd128")
)))]
const ARCHITECTURES: &[ImplementationSupport] = &[];

// NO_PILLOW_SUPPORT: Color3DLut applies its table directly to native YCbCr samples.
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu_core_only(
    OperationId::Color3DLut,
    SOURCE_MODE,
    OutputModeRule::ByTargetMode,
    &super::super::ops::TARGET_INPUTS,
    ARCHITECTURES,
    "the core applies the lookup table to native YCbCr channel values without a mode conversion",
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    size: (u32, u32, u32),
    table: &'a [f64],
    channels: u32,
    target_mode: Mode,
    ctx: &ExecutionContext,
) -> Result<super::super::helpers::strategy::Strategy<'a>, PilError> {
    super::super::helpers::strategy::Strategy::prepare(
        image,
        SOURCE_MODE,
        size,
        table,
        channels,
        target_mode,
        SUPPORT,
        ctx,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    prepared: super::super::helpers::strategy::Strategy<'_>,
) -> Result<DynamicImage, PilError> {
    let (image, size, table, channels, target_mode, selection) = prepared.into_parts();
    let DynamicImage::ImageYCbCr8(image) = image else {
        return Err(PilError::InternalError(
            "prepared Color3DLut source mode did not match its strategy".into(),
        ));
    };
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::color3dlut_impl::execute(image, size, table, channels, target_mode)
        }
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "avx2")
        ))]
        Architecture::Sse2 => {
            super::sse2::color3dlut_impl::execute(image, size, table, channels, target_mode)
        }
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx2"
        ))]
        Architecture::Avx2 => {
            super::avx2::color3dlut_impl::execute(image, size, table, channels, target_mode)
        }
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        Architecture::Neon => {
            super::neon::color3dlut_impl::execute(image, size, table, channels, target_mode)
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Architecture::WasmSimd128 => {
            super::wasm_simd128::color3dlut_impl::execute(image, size, table, channels, target_mode)
        }
        _ => Err(PilError::InternalError(
            "selected Color3DLut architecture has no YCbCr implementation".into(),
        )),
    }
}
