//! WebAssembly SIMD128 Sharpness implementation for exact mode ImageLumaA8.

use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-02/sharpness-vector-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::GrayAlphaImage,
    factor: f64,
) -> Result<crate::raster::GrayAlphaImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness_vector::execute_image::<
        _,
        2,
        1,
        false,
        false,
        false,
    >(source, factor)
}
