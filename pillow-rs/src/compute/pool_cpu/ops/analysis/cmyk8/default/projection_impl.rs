use crate::compute::pool_cpu::ops::analysis::helpers::projection::ProjectionAxes;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(image: &RgbaImage) -> Result<ProjectionAxes, crate::error::PilError> {
    crate::compute::pool_cpu::ops::analysis::helpers::projection::cmyk_projection(image)
}
