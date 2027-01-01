//! Scalar FMA implementation for filtered ImageI32 Resize on x86.

use super::super::super::helpers::strategy::require_architecture;
use crate::compute::ExecutionContext;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::ops::pil_resize::{PortableSeparateMulAdd, X86FmaToken};
use crate::pipeline::ResampleFilter;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2027-01-01/i32-x86-rounding; parity=pending; benchmark=pending
pub(crate) fn execute(
    context: &ExecutionContext,
    input: &RgbaImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: super::super::super::helpers::typed_nearest::BoxBounds,
    selection: &StrategySelection,
) -> Result<RgbaImage, PilError> {
    let architecture = require_architecture(context, selection)?;
    let _fma = X86FmaToken::from_context(context, architecture).ok_or_else(|| {
        PilError::InternalError(
            "ImageI32 AVX FMA strategy received an ineligible execution context".into(),
        )
    })?;
    super::super::default::resize_impl::execute_with_pass_fma(
        input,
        width,
        height,
        filter,
        bounds,
        &PortableSeparateMulAdd,
        &PortableSeparateMulAdd,
    )
}
