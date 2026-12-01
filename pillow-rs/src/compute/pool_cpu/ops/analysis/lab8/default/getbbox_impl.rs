use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-01; parity=pass@migration-parity-ce27789f012649d996559f0dd88e5919; benchmark=pending
pub(crate) fn execute(image: &RgbImage, _alpha_only: bool) -> BBox {
    bbox::lab8(image)
}
