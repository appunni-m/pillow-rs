//! `ImageRgbPremultiplied8` Color3DLut support and architecture strategy binding.

use super::super::rgba8::default::color3dlut_impl;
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

const SOURCE_MODE: Mode = Mode::ImageRgbPremultiplied8;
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
    StrategyGuard::Color3DLutVector { source_channels: 4 },
);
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
    StrategyGuard::Color3DLutVector { source_channels: 4 },
);
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
const NEON_SUPPORT: ImplementationSupport = ImplementationSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    Architecture::Neon,
    true,
    &[Architecture::Neon],
    StrategyGuard::Color3DLutVector { source_channels: 4 },
);
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
const WASM_SIMD128_SUPPORT: ImplementationSupport = ImplementationSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    Architecture::WasmSimd128,
    true,
    &[Architecture::WasmSimd128],
    StrategyGuard::Color3DLutVector { source_channels: 4 },
);

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "avx2"
))]
const ARCHITECTURES: &[ImplementationSupport] = &[AVX2_SUPPORT];
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2",
    not(target_feature = "avx2")
))]
const ARCHITECTURES: &[ImplementationSupport] = &[SSE2_SUPPORT];
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
const ARCHITECTURES: &[ImplementationSupport] = &[NEON_SUPPORT];
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
const ARCHITECTURES: &[ImplementationSupport] = &[WASM_SIMD128_SUPPORT];
#[cfg(not(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx2"
    ),
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2",
        not(target_feature = "avx2")
    ),
    all(target_arch = "aarch64", target_feature = "neon"),
    all(target_arch = "wasm32", target_feature = "simd128")
)))]
const ARCHITECTURES: &[ImplementationSupport] = &[];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Color3DLut,
    SOURCE_MODE,
    OutputModeRule::ByTargetMode,
    &super::super::ops::FOUR_CHANNEL_SOURCE_INPUTS,
    ARCHITECTURES,
);

// VERIFY: source=reviewed@2027-01-01/color3dlut-shared; parity=pending; benchmark=pending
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

// VERIFY: source=reviewed@2027-01-01/color3dlut-shared; parity=pending; benchmark=pending
pub(crate) fn execute(
    prepared: super::super::helpers::strategy::Strategy<'_>,
) -> Result<DynamicImage, PilError> {
    let (image, size, table, channels, target_mode, selection) = prepared.into_parts();
    let DynamicImage::ImageRgbPremultiplied8(image) = image else {
        return Err(PilError::InternalError(
            "prepared Color3DLut source mode did not match its strategy".into(),
        ));
    };
    match selection.implementation.architecture {
        Architecture::Default => {
            color3dlut_impl::execute(image, size, table, channels, target_mode)
        }
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "avx2")
        ))]
        Architecture::Sse2 => super::super::rgba8::sse2::color3dlut_impl::execute(
            image,
            size,
            table,
            channels,
            target_mode,
        ),
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx2"
        ))]
        Architecture::Avx2 => super::super::rgba8::avx2::color3dlut_impl::execute(
            image,
            size,
            table,
            channels,
            target_mode,
        ),
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        Architecture::Neon => super::super::rgba8::neon::color3dlut_impl::execute(
            image,
            size,
            table,
            channels,
            target_mode,
        ),
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Architecture::WasmSimd128 => super::super::rgba8::wasm_simd128::color3dlut_impl::execute(
            image,
            size,
            table,
            channels,
            target_mode,
        ),
        _ => Err(PilError::InternalError(
            "selected Color3DLut architecture has no ImageRgbPremultiplied8 implementation".into(),
        )),
    }
}
