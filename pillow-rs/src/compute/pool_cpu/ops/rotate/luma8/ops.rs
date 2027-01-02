//! Exact ImageLuma8 Rotate support and architecture strategies.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::rotate::helpers::strategy;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) type Input = crate::raster::GrayImage;

pub(crate) struct Rotate<'a> {
    input: &'a Input,
    request: RotateRequest,
}

pub(crate) type Strategy<'a> = Prepared<Rotate<'a>>;

static ARCHITECTURES: [ImplementationSupport; 9] = [
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::Avx2,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx2"
        )),
        &[Architecture::Avx2],
        StrategyGuard::RotateVectorBytes {
            channels: 1,
            force_nearest: false,
            bilinear: !cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx",
                target_feature = "fma"
            )),
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::Sse2,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "avx2")
        )),
        &[Architecture::Sse2],
        StrategyGuard::RotateVectorBytes {
            channels: 1,
            force_nearest: false,
            bilinear: !cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx",
                target_feature = "fma"
            )),
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::AvxFma,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx",
            target_feature = "fma"
        )),
        &[Architecture::AvxFma],
        StrategyGuard::RotateVectorBytes {
            channels: 1,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::Avx2Fma,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx2",
            target_feature = "fma"
        )),
        &[Architecture::Avx2Fma],
        StrategyGuard::RotateVectorBytes {
            channels: 1,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::Neon,
        cfg!(all(target_arch = "aarch64", target_feature = "neon")),
        &[Architecture::Neon],
        StrategyGuard::RotateVectorBytes {
            channels: 1,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::WasmSimd128,
        cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
        &[Architecture::WasmSimd128],
        StrategyGuard::RotateVectorBytes {
            channels: 1,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::Aarch64,
        cfg!(target_arch = "aarch64"),
        &[],
        StrategyGuard::Always,
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::X86,
        cfg!(target_arch = "x86"),
        &[],
        StrategyGuard::Always,
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageLuma8,
        Architecture::X86_64,
        cfg!(target_arch = "x86_64"),
        &[],
        StrategyGuard::Always,
    ),
];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Rotate,
    Mode::ImageLuma8,
    OutputModeRule::Preserve,
    super::super::ops::ROTATE_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a Input,
    request: RotateRequest,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = strategy::facts(input, request);
    let selection = strategy::select(SUPPORT, facts, context)?;
    Ok(Prepared::new(Rotate { input, request }, selection))
}

// VERIFY: source=reviewed@2027-01-02/rotate-byte-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let architecture = plan.selection().implementation.architecture;
    let rotate = plan.implementation;
    match architecture {
        Architecture::Aarch64 => super::aarch64::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::X86 => super::x86::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::X86_64 => super::x86_64::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::Avx2 | Architecture::Avx2Fma => {
            super::avx2::rotate_impl::execute(rotate.input, rotate.request)
                .map(DynamicImage::ImageLuma8)
        }
        Architecture::AvxFma => super::avx::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::Default => super::default::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::Sse2 => super::sse2::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::Neon => super::neon::rotate_impl::execute(rotate.input, rotate.request)
            .map(DynamicImage::ImageLuma8),
        Architecture::WasmSimd128 => {
            super::wasm_simd128::rotate_impl::execute(rotate.input, rotate.request)
                .map(DynamicImage::ImageLuma8)
        }
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Rotate mode ImageLuma8"
        ))),
    }
}
