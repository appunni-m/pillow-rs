//! Exact luma_a16 crop semantics and its declared architecture strategy.

// NO_PILLOW_SUPPORT: typed native sample crop extends the Pillow operation surface.

use crate::compute::{
    ExecutionContext,
    registry::support::{ModeSupport, OperationId},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

use super::super::helpers::crop::CropRegion;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu_core_only(
    OperationId::Crop,
    Mode::ImageLumaA16,
    crate::compute::registry::support::OutputModeRule::Preserve,
    super::default::crop_impl::INPUTS,
    &[],
    "typed native sample crop extends Pillow for this internal raster identity",
);

pub(crate) enum ArchitectureStrategy<'a> {
    Default(super::default::crop_impl::Crop<'a>),
}

pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a super::default::crop_impl::Input,
    region: CropRegion,
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let implementation = super::default::crop_impl::prepare(image, region);
    let selection = SUPPORT.select_serial(ctx)?;
    Ok(Prepared::new(
        ArchitectureStrategy::Default(implementation),
        selection,
    ))
}

// VERIFY: source=reviewed@2026-12-09; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    match strategy.implementation {
        ArchitectureStrategy::Default(implementation) => {
            super::default::crop_impl::execute(implementation)
        }
    }
}
