use crate::compute::pool_cpu::ops::enhance::helpers::color_saturation::{self, BASE_CMYK};
use crate::error::PilError;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2027-01-02/color-vector-arithmetic; parity=pending; benchmark=pending
pub(crate) fn execute(source: &RgbaImage, factor: f64) -> Result<RgbaImage, PilError> {
    color_saturation::execute_vector::<_, 4, BASE_CMYK, false>(source, factor)
}
