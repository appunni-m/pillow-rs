//! Exact ImageI16N Rotate support and serial strategy.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::rotate::helpers::strategy;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::Luma<u16>, Vec<u16>>;

pub(crate) struct Rotate<'a> {
    input: &'a Input,
    request: RotateRequest,
}

pub(crate) type Strategy<'a> = Prepared<Rotate<'a>>;

// VERIFY: source=reviewed@2027-01-02/rotate-i16-architecture; parity=pending; benchmark=pending
const ARCHITECTURES: [ImplementationSupport; 1] = [ImplementationSupport::cpu(
    OperationId::Rotate,
    Mode::ImageI16N,
    Architecture::Aarch64,
    cfg!(target_arch = "aarch64"),
    &[],
    StrategyGuard::Always,
)];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Rotate,
    Mode::ImageI16N,
    OutputModeRule::Preserve,
    super::super::ops::ROTATE_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2027-01-02/rotate-i16-architecture; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a Input,
    request: RotateRequest,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = strategy::facts(input, request);
    let selection = strategy::select(SUPPORT, facts, context)?;
    Ok(Prepared::new(Rotate { input, request }, selection))
}

// VERIFY: source=reviewed@2027-01-02/rotate-i16-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let architecture = plan.selection().implementation.architecture;
    let input = plan.implementation.input;
    let request = plan.implementation.request;
    let image = match architecture {
        Architecture::Default => super::default::rotate_impl::execute(input, request),
        Architecture::Aarch64 => super::aarch64::rotate_impl::execute(input, request),
        arch => Err(PilError::InternalError(format!(
            "unexpected {arch:?} architecture selected for Rotate"
        ))),
    }?;
    Ok(DynamicImage::ImageI16N(image))
}
