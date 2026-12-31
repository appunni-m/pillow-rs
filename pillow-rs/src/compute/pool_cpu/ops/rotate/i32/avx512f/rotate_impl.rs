use crate::compute::pool_cpu::ops::rotate::helpers::vector_typed_bilinear;
use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{Mode, RgbaImage};

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &RgbaImage,
    request: RotateRequest,
    selection: &StrategySelection,
) -> Result<RgbaImage, PilError> {
    vector_typed_bilinear::execute_avx512f::<false>(input, request, selection, Mode::ImageI32)
}
