use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::GrayAlphaImage;
use crate::raster::buffer::HiddenPixelLanes;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &GrayAlphaImage,
    alpha_only: bool,
    hidden_lanes: Option<&HiddenPixelLanes>,
) -> BBox {
    bbox::luma_alpha8(image, alpha_only, hidden_lanes)
}
