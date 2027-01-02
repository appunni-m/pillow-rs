//! Exact ImageF32 Rotate support and serial strategy.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::rotate::helpers::strategy;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) type Input = crate::raster::RgbaImage;

pub(crate) struct Rotate<'a> {
    input: &'a Input,
    request: RotateRequest,
}

pub(crate) type Strategy<'a> = Prepared<Rotate<'a>>;

static ARCHITECTURES: [ImplementationSupport; 11] = [
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::RotateTypedAvx512F { channels: 4 },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::Avx2,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx2"
        )),
        &[Architecture::Avx2],
        StrategyGuard::RotateVectorBytes {
            channels: 4,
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
        Mode::ImageF32,
        Architecture::Sse2,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "avx2")
        )),
        &[Architecture::Sse2],
        StrategyGuard::RotateVectorBytes {
            channels: 4,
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
        Mode::ImageF32,
        Architecture::AvxFma,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx",
            target_feature = "fma"
        )),
        &[Architecture::AvxFma],
        StrategyGuard::RotateVectorBytes {
            channels: 4,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::Avx2Fma,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "avx2",
            target_feature = "fma"
        )),
        &[Architecture::Avx2Fma],
        StrategyGuard::RotateVectorBytes {
            channels: 4,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::Neon,
        cfg!(all(target_arch = "aarch64", target_feature = "neon")),
        &[Architecture::Neon],
        StrategyGuard::RotateVectorBytes {
            channels: 4,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::WasmSimd128,
        cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
        &[Architecture::WasmSimd128],
        StrategyGuard::RotateVectorBytes {
            channels: 4,
            force_nearest: false,
            bilinear: true,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::Aarch64,
        cfg!(target_arch = "aarch64"),
        &[],
        StrategyGuard::Always,
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::X86,
        cfg!(target_arch = "x86"),
        &[],
        StrategyGuard::Always,
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::X86_64,
        cfg!(target_arch = "x86_64"),
        &[],
        StrategyGuard::Always,
    ),
    ImplementationSupport::cpu(
        OperationId::Rotate,
        Mode::ImageF32,
        Architecture::Wasm32,
        cfg!(target_arch = "wasm32"),
        &[],
        StrategyGuard::Always,
    ),
];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Rotate,
    Mode::ImageF32,
    OutputModeRule::Preserve,
    super::super::ops::ROTATE_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2027-01-02/rotate-byte-dispatch-review; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a Input,
    request: RotateRequest,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = strategy::facts(input, request);
    let selection = strategy::select(SUPPORT, facts, context)?;
    Ok(Prepared::new(Rotate { input, request }, selection))
}

// VERIFY: source=reviewed@2027-01-02/rotate-byte-dispatch-review; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let selection = *plan.selection();
    let architecture = selection.implementation.architecture;
    let rotate = plan.implementation;
    let output = match architecture {
        Architecture::Aarch64 => super::aarch64::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::X86 => super::x86::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::X86_64 => super::x86_64::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::Default => super::default::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::Wasm32 => super::wasm32::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::Avx512F => {
            super::avx512f::rotate_impl::execute(rotate.input, rotate.request, &selection)
        }
        Architecture::Avx2 | Architecture::Avx2Fma => {
            super::avx2::rotate_impl::execute(rotate.input, rotate.request)
        }
        Architecture::AvxFma => super::avx::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::Sse2 => super::sse2::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::Neon => super::neon::rotate_impl::execute(rotate.input, rotate.request),
        Architecture::WasmSimd128 => {
            super::wasm_simd128::rotate_impl::execute(rotate.input, rotate.request)
        }
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Rotate mode ImageF32"
        ))),
    }?;
    Ok(DynamicImage::ImageF32(output))
}
