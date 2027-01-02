//! WebAssembly SIMD128 Sharpness implementation for exact mode ImageCmyk8.

use crate::error::PilError;

// VERIFY: source=reviewed@2027-01-02/sharpness-vector-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &crate::raster::RgbaImage,
    factor: f64,
) -> Result<crate::raster::RgbaImage, PilError> {
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness_vector::execute_image::<
        _,
        4,
        4,
        false,
        false,
        false,
    >(source, factor)
}
