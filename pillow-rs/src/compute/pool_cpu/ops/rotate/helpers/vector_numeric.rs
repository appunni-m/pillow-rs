//! Selects typed I/F vector kernels after exact-mode strategy admission.

use crate::compute::pool_cpu::ops::rotate::ops::RotateRequest;
use crate::error::PilError;
use crate::raster::RgbaImage;

// VERIFY: source=reviewed@2027-01-02/rotate-vector-architecture; parity=pending; benchmark=pending
pub(crate) fn execute<const FLOAT: bool, const GEOMETRY_FUSED: bool, const BILINEAR_FUSED: bool>(
    image: &RgbaImage,
    request: RotateRequest,
) -> Result<RgbaImage, PilError> {
    if image.width() == 0
        || image.height() == 0
        || super::geometry::identity_contract(request)
        || super::geometry::discrete_fast_angle(request, image.width(), image.height()).is_some()
    {
        return super::vector::execute::<
            crate::raster::Rgba<u8>,
            4,
            false,
            false,
            GEOMETRY_FUSED,
            BILINEAR_FUSED,
        >(image, request);
    }
    if request.nearest {
        super::vector_nearest::execute::<crate::raster::Rgba<u8>, 4>(image, request)
    } else {
        super::vector_typed_bilinear::execute::<FLOAT, GEOMETRY_FUSED>(image, request)
    }
}
