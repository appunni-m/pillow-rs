use crate::compute::pool_cpu::ops::analysis::helpers::bbox::{self, BBox};
use crate::raster::RgbImage;

// TODO(pillow-rs#3ptb): Rerun LAB GetBBox cases against the raw three-band
// predicate; the prior focused receipt used the old neutral-chroma shortcut.
// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn execute(image: &RgbImage, _alpha_only: bool) -> BBox {
    bbox::rgb8(image)
}
