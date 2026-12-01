use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::RgbImage;

// VERIFY: source=reviewed@2026-12-01; parity=passed@2026-11-30; benchmark=pending
pub(crate) fn execute(image: &RgbImage, _alpha_only: bool) -> BBox {
    bbox::lab8(image)
}
