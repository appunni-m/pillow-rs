//! Exact I32 Point-to-L mode and architecture strategies.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::eval::helpers::strategy;
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
    StrategySelection,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

const LUT_ENTRIES: usize = 65_536;
const SOURCE_CHANNELS: u8 = 4;
const AVX512F_MINIMUM_BYTES: usize = 64;
const AVX512F_REQUIRED: &[Architecture] = &[Architecture::Avx512F];
const INPUTS: &[InputContract] = &[
    InputContract::PointI32LutEntries {
        entries: LUT_ENTRIES,
    },
    InputContract::ExactNativeBytes {
        channels: SOURCE_CHANNELS,
        overflow_reason: "Point I32 native byte dimensions overflowed",
        mismatch_reason: "Point I32 source byte length did not match its dimensions",
    },
];

static ARCHITECTURES: [ImplementationSupport; 1] = [ImplementationSupport::cpu(
    OperationId::PointModeOutput,
    Mode::ImageI32,
    Architecture::Avx512F,
    cfg!(any(target_arch = "x86", target_arch = "x86_64")),
    AVX512F_REQUIRED,
    StrategyGuard::NativePointwiseBytesAtLeast {
        channels: SOURCE_CHANNELS,
        minimum_bytes: AVX512F_MINIMUM_BYTES,
    },
)];

/// Pillow's I-to-L route clamps signed I samples into a 65,536-entry table.
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::PointModeOutput,
    Mode::ImageI32,
    OutputModeRule::Fixed(Mode::ImageLuma8),
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) enum ArchitectureStrategy<'a> {
    Default { input: &'a RgbaImage, lut: &'a [u8] },
    Avx512F(super::avx512f::point_impl::Kernel<'a>),
}

pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a RgbaImage,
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
        Architecture::Default => ArchitectureStrategy::Default { input, lut },
        Architecture::Avx512F => {
            ArchitectureStrategy::Avx512F(super::avx512f::point_impl::prepare(
                input.as_raw(),
                input.width(),
                input.height(),
                lut,
            )?)
        }
        architecture => {
            return Err(PilError::InternalError(format!(
                "unexpected {architecture:?} architecture selected for PointModeOutput mode I"
            )));
        }
    };
    Ok(Prepared::new(implementation, selection))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    strategy: Strategy<'_>,
    ctx: &ExecutionContext,
) -> Result<(DynamicImage, StrategySelection), PilError> {
    let selection = *strategy.selection();
    if selection.requested_backend != ctx.backend()
        || selection.requested_architecture != ctx.architecture()
    {
        return Err(PilError::InternalError(
            "Point I32 strategy context changed after preparation".into(),
        ));
    }
    let output = match strategy.implementation {
        ArchitectureStrategy::Default { input, lut } => {
            super::default::point_impl::to_luma(input, lut)?
        }
        ArchitectureStrategy::Avx512F(kernel) => {
            super::avx512f::point_impl::execute(kernel, &selection, ctx)?
        }
    };
    Ok((DynamicImage::ImageLuma8(output), selection))
}
