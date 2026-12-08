//! Exact-mode support and architecture selection for ImageF32 Reduce.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule, RequestFacts,
    StrategyInputs,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

const INPUTS: &[InputContract] = &[InputContract::ReduceFactors {
    identity_only: false,
}];

static ARCHITECTURES: [ImplementationSupport; 5] =
    super::super::helpers::strategy::native_f32_architectures(OperationId::Reduce, Mode::ImageF32);

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Reduce,
    Mode::ImageF32,
    OutputModeRule::Preserve,
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) enum ArchitectureStrategy<'a> {
    Default {
        input: &'a crate::raster::RgbaImage,
        x_factor: u32,
        y_factor: u32,
    },
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    Avx {
        input: &'a crate::raster::RgbaImage,
        x_factor: u32,
        y_factor: u32,
    },
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    Avx512F {
        input: &'a crate::raster::RgbaImage,
        x_factor: u32,
        y_factor: u32,
        context: ExecutionContext,
    },
    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2",
        not(target_feature = "avx")
    ))]
    Sse2 {
        input: &'a crate::raster::RgbaImage,
        x_factor: u32,
        y_factor: u32,
    },
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    Neon {
        input: &'a crate::raster::RgbaImage,
        x_factor: u32,
        y_factor: u32,
    },
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    WasmSimd128 {
        input: &'a crate::raster::RgbaImage,
        x_factor: u32,
        y_factor: u32,
    },
}

pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a crate::raster::RgbaImage,
    facts: StrategyInputs,
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let (x_factor, y_factor) = match facts.request {
        RequestFacts::Reduce { x_factor, y_factor } => (x_factor, y_factor),
        _ => {
            return Err(PilError::InternalError(
                "Reduce mode strategy received facts for another operation".into(),
            ));
        }
    };
    let selection = super::super::helpers::strategy::select_mode(SUPPORT, facts, ctx)?;
    let implementation = match selection.implementation.architecture {
        Architecture::Default => ArchitectureStrategy::Default {
            input,
            x_factor,
            y_factor,
        },
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx => ArchitectureStrategy::Avx {
            input,
            x_factor,
            y_factor,
        },
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => ArchitectureStrategy::Avx512F {
            input,
            x_factor,
            y_factor,
            context: *ctx,
        },
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "avx")
        ))]
        Architecture::Sse2 => ArchitectureStrategy::Sse2 {
            input,
            x_factor,
            y_factor,
        },
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        Architecture::Neon => ArchitectureStrategy::Neon {
            input,
            x_factor,
            y_factor,
        },
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Architecture::WasmSimd128 => ArchitectureStrategy::WasmSimd128 {
            input,
            x_factor,
            y_factor,
        },
        architecture => {
            return Err(PilError::InternalError(format!(
                "unexpected {architecture:?} architecture selected for ImageF32 Reduce"
            )));
        }
    };
    Ok(Prepared::new(implementation, selection))
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let selection = *strategy.selection();
    match strategy.implementation {
        ArchitectureStrategy::Default {
            input,
            x_factor,
            y_factor,
        } => super::default::reduce_impl::execute(input, x_factor, y_factor),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        ArchitectureStrategy::Avx {
            input,
            x_factor,
            y_factor,
        } => super::avx::reduce_impl::execute(input, x_factor, y_factor),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        ArchitectureStrategy::Avx512F {
            input,
            x_factor,
            y_factor,
            context,
        } => super::avx512f::reduce_impl::execute(&context, &selection, input, x_factor, y_factor),
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "avx")
        ))]
        ArchitectureStrategy::Sse2 {
            input,
            x_factor,
            y_factor,
        } => super::sse2::reduce_impl::execute(input, x_factor, y_factor),
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        ArchitectureStrategy::Neon {
            input,
            x_factor,
            y_factor,
        } => super::neon::reduce_impl::execute(input, x_factor, y_factor),
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        ArchitectureStrategy::WasmSimd128 {
            input,
            x_factor,
            y_factor,
        } => super::wasm_simd128::reduce_impl::execute(input, x_factor, y_factor),
    }
}
