//! Exact ImageLumaA16 Rotate support and serial strategy.

// NO_PILLOW_SUPPORT: ImageLumaA16 is an internal raster identity. Rotate keeps native samples and uses the core fill mapping documented here.
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::pool_cpu::ops::rotate::helpers::strategy;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) type Input = crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>;

pub(crate) struct Rotate<'a> {
    input: &'a Input,
    request: RotateRequest,
}

pub(crate) type Strategy<'a> = Prepared<Rotate<'a>>;

// VERIFY: source=reviewed@2027-01-02/rotate-native-architecture; parity=pending; benchmark=pending
const ARCHITECTURES: [ImplementationSupport; 1] = [ImplementationSupport::cpu(
    OperationId::Rotate,
    Mode::ImageLumaA16,
    Architecture::Aarch64,
    cfg!(target_arch = "aarch64"),
    &[],
    StrategyGuard::Always,
)];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu_core_only(
    OperationId::Rotate,
    Mode::ImageLumaA16,
    OutputModeRule::Preserve,
    super::super::ops::ROTATE_INPUTS,
    &ARCHITECTURES,
    "native typed Rotate is a core extension for this internal raster identity",
);

// VERIFY: source=reviewed@2027-01-02/rotate-native-architecture; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a Input,
    request: RotateRequest,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let facts = strategy::facts(input, request);
    let selection = strategy::select(SUPPORT, facts, context)?;
    Ok(Prepared::new(Rotate { input, request }, selection))
}

// VERIFY: source=reviewed@2027-01-02/rotate-native-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let architecture = plan.selection().implementation.architecture;
    let input = plan.implementation.input;
    let request = plan.implementation.request;
    let image = match architecture {
        Architecture::Default => super::default::rotate_impl::execute(input, request),
        Architecture::Aarch64 => super::aarch64::rotate_impl::execute(input, request),
        arch => Err(PilError::InternalError(format!(
            "unexpected {arch:?} architecture selected for Rotate ImageLumaA16"
        ))),
    }?;
    Ok(DynamicImage::ImageLumaA16(image))
}
