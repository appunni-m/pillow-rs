use super::super::ops::{FilterRequest, pillow_kernel};
use crate::compute::Architecture;
use crate::compute::registry::support::{
    ModeSupport, OperationId, RejectionKind, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(super) const MODE: Mode = Mode::ImageI16L;

// VERIFY: source=reviewed@2027-01-01/i16-filter-rejection; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn support(operation: OperationId) -> ModeSupport {
    match operation {
        OperationId::Filter3x3 | OperationId::Filter5x5 => pillow_kernel(operation, MODE, &[]),
        _ => ModeSupport::Rejected {
            mode: MODE,
            reason: "image has wrong mode",
            kind: RejectionKind::ValueError,
        },
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn execute(
    image: &DynamicImage,
    request: FilterRequest,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageI16L(image) = image else {
        return Err(PilError::InternalError(
            "prepared I;16L filter strategy received a mismatched raster variant".into(),
        ));
    };
    if selection.implementation.architecture != Architecture::Default {
        return Err(PilError::InternalError(
            "I;16L selected an unowned architecture".into(),
        ));
    }
    super::default::execute(image, request)
}
