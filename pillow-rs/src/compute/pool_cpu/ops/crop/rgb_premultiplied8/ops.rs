//! Exact rgb_premultiplied8 crop semantics and its declared architecture strategy.

use crate::compute::{
    ExecutionContext,
    registry::support::{ModeSupport, OperationId},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

use super::super::helpers::crop::CropRegion;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::serial(
    OperationId::Crop,
    Mode::ImageRgbPremultiplied8,
    super::default::crop_impl::INPUTS,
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
    let implementation = super::default::crop_impl::prepare(image, region)?;
    let selection = SUPPORT.select_serial(ctx)?;
    Ok(Prepared::new(
        ArchitectureStrategy::Default(implementation),
        selection,
    ))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    match strategy.implementation {
        ArchitectureStrategy::Default(implementation) => {
            super::default::crop_impl::execute(implementation)
        }
    }
}
