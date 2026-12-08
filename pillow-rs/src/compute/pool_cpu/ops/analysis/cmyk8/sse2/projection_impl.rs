use crate::compute::pool_cpu::ops::analysis::helpers::projection_vector::VectorProjection;
use crate::raster::RgbaImage;
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(image: &RgbaImage) -> Result<VectorProjection, crate::error::PilError> {
    crate::compute::pool_cpu::ops::analysis::helpers::projection_vector::cmyk_projection(image)
}
