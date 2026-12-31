//! Exact ImageRgb8 Eval support and architecture composition.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::eval::helpers::{strategy, vector};
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

const CHANNELS: usize = 3;
const INPUTS: &[InputContract] = &[
    InputContract::ByteLutEntries {
        channels: CHANNELS as u8,
    },
    InputContract::ExactNativeBytes {
        channels: CHANNELS as u8,
        overflow_reason: "Eval native byte dimensions overflowed",
        mismatch_reason: "Eval source byte length did not match its dimensions",
    },
];

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 4] =
    super::super::helpers::strategy::cpu_architectures_for(Mode::ImageRgb8, CHANNELS as u8);

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Eval,
    Mode::ImageRgb8,
    OutputModeRule::Preserve,
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) enum ArchitectureStrategy<'a> {
    Default(super::default::Kernel<'a>),
    Sse2(vector::Kernel<'a, CHANNELS>),
    Neon(vector::Kernel<'a, CHANNELS>),
    Avx512F(vector::Kernel<'a, CHANNELS>),
    WasmSimd128(vector::Kernel<'a, CHANNELS>),
}

pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a RgbImage,
    lut: &'a [u8],
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = strategy::facts(
        input.width(),
        input.height(),
        input.as_raw().len(),
        lut.len(),
    );
    let selection = strategy::select(SUPPORT, facts, ctx)?;
    let implementation = match selection.implementation.architecture {
        Architecture::Default => ArchitectureStrategy::Default(super::default::prepare(input, lut)),
        Architecture::Avx512F => ArchitectureStrategy::Avx512F(vector::prepare::<CHANNELS>(
            input.as_raw(),
            input.width(),
            input.height(),
            lut,
        )?),
        Architecture::Sse2 => ArchitectureStrategy::Sse2(vector::prepare::<CHANNELS>(
            input.as_raw(),
            input.width(),
            input.height(),
            lut,
        )?),
        Architecture::Neon => ArchitectureStrategy::Neon(vector::prepare::<CHANNELS>(
            input.as_raw(),
            input.width(),
            input.height(),
            lut,
        )?),
        Architecture::WasmSimd128 => ArchitectureStrategy::WasmSimd128(
            vector::prepare::<CHANNELS>(input.as_raw(), input.width(), input.height(), lut)?,
        ),
        architecture => {
            return Err(PilError::InternalError(format!(
                "unexpected {architecture:?} architecture selected for Eval mode ImageRgb8"
            )));
        }
    };
    Ok(Prepared::new(implementation, selection))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn from_vector(output: vector::Output) -> Result<super::default::eval_impl::Input, PilError> {
    super::default::eval_impl::Input::from_raw(output.width, output.height, output.bytes)
        .ok_or_else(|| PilError::InternalError("Eval LUT output dimensions were invalid".into()))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let selection = *strategy.selection();
    match strategy.implementation {
        ArchitectureStrategy::Default(kernel) => {
            super::default::execute(kernel).map(DynamicImage::ImageRgb8)
        }
        ArchitectureStrategy::Sse2(kernel) => vector::execute_sse2(kernel)
            .and_then(from_vector)
            .map(DynamicImage::ImageRgb8),
        ArchitectureStrategy::Neon(kernel) => super::neon::execute(kernel)
            .and_then(from_vector)
            .map(DynamicImage::ImageRgb8),
        ArchitectureStrategy::Avx512F(kernel) => vector::execute_avx512f(kernel, &selection)
            .and_then(from_vector)
            .map(DynamicImage::ImageRgb8),
        ArchitectureStrategy::WasmSimd128(kernel) => vector::execute_wasm_simd128(kernel)
            .and_then(from_vector)
            .map(DynamicImage::ImageRgb8),
    }
}
