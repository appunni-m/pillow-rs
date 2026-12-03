//! ImageOps.expand strategy for exact ImageI16L storage.

use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OutputModeRule, PaletteKnowledge, StrategyInputs,
};
use crate::compute::{ExecutionContext, pool_cpu::helpers::execution::prepared::Prepared};
use crate::error::PilError;
use crate::pipeline::NativeColorInput;
use crate::raster::{DynamicImage, Mode};

#[path = "default/expand_impl.rs"]
mod default;

const INPUTS: &[InputContract] = &[
    InputContract::ExpandedDimensions { bytes_per_pixel: 2 },
    InputContract::ExpandFill(crate::compute::registry::support::ExpandFillRule::NativeU16),
];
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Expand,
    Mode::ImageI16L,
    OutputModeRule::Preserve,
    INPUTS,
    &[],
);

pub(crate) enum ArchitectureStrategy<'a> {
    Default(default::Kernel<'a>),
}

pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a default::Input,
    border: crate::pipeline::ExpandMargins,
    fill: (u8, u8, u8, u8),
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    prepare_with_native_fill(input, border, fill, None, ctx)
}

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn prepare_with_native_fill<'a>(
    input: &'a default::Input,
    border: crate::pipeline::ExpandMargins,
    fill: (u8, u8, u8, u8),
    native_fill: Option<NativeColorInput>,
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = StrategyInputs {
        width: input.width(),
        height: input.height(),
        byte_len: Some(std::mem::size_of_val(input.as_raw().as_slice())),
        palette: PaletteKnowledge::Unknown,
        request: Default::default(),
    }
    .with_expand_border(border);
    let selection = super::super::helpers::strategy::select_expand(SUPPORT, facts, ctx)?;
    let kernel = default::prepare(input, border, fill, native_fill);
    Ok(Prepared::new(
        ArchitectureStrategy::Default(kernel),
        selection,
    ))
}

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    match strategy.implementation {
        ArchitectureStrategy::Default(kernel) => {
            default::execute(kernel).map(DynamicImage::ImageI16L)
        }
    }
}
