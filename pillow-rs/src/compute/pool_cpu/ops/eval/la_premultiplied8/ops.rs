//! ImageLaPremultiplied8 Eval support and architecture selection.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::eval::helpers::vector;
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode};

const CHANNELS: usize = 2;
const INPUTS: &[InputContract] = &[
    InputContract::ByteLutEntries { channels: 2 },
    InputContract::ExactNativeBytes {
        channels: 2,
        overflow_reason: "Eval native byte dimensions overflowed",
        mismatch_reason: "Eval source byte length did not match its dimensions",
    },
];

static ARCHITECTURES: [ImplementationSupport; 1] =
    super::super::helpers::strategy::avx512f_architecture_for(
        OperationId::Eval,
        Mode::ImageLaPremultiplied8,
        CHANNELS as u8,
    );

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Eval,
    Mode::ImageLaPremultiplied8,
    OutputModeRule::Preserve,
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) enum ArchitectureStrategy<'a> {
    Default(super::default::Kernel<'a>),
    Avx512F(vector::Kernel<'a, CHANNELS>),
}

pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a GrayAlphaImage,
    lut: &'a [u8],
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = super::super::helpers::strategy::facts(
        input.width(),
        input.height(),
        input.as_raw().len(),
        lut.len(),
    );
    let selection = super::super::helpers::strategy::select(SUPPORT, facts, ctx)?;
    let implementation = match selection.implementation.architecture {
        Architecture::Default => ArchitectureStrategy::Default(super::default::prepare(input, lut)),
        Architecture::Avx512F => ArchitectureStrategy::Avx512F(vector::prepare::<CHANNELS>(
            input.as_raw(),
            input.width(),
            input.height(),
            lut,
        )?),
        architecture => {
            return Err(PilError::InternalError(format!(
                "unexpected {architecture:?} architecture selected for Eval mode ImageLaPremultiplied8"
            )));
        }
    };
    Ok(Prepared::new(implementation, selection))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn from_vector(output: vector::Output) -> Result<super::default::eval_impl::Input, PilError> {
    super::default::eval_impl::Input::from_raw(output.width, output.height, output.bytes)
        .ok_or_else(|| PilError::InternalError("Eval LUT output dimensions were invalid".into()))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let selection = *strategy.selection();
    match strategy.implementation {
        ArchitectureStrategy::Default(kernel) => {
            super::default::execute(kernel).map(DynamicImage::ImageLaPremultiplied8)
        }
        ArchitectureStrategy::Avx512F(kernel) => vector::execute_avx512f(kernel, &selection)
            .and_then(from_vector)
            .map(DynamicImage::ImageLaPremultiplied8),
    }
}
