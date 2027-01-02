//! Bind the scalar I32 kernel to an exact architecture arithmetic policy.

macro_rules! scalar_transform_strategy {
    ($arithmetic:ty) => {
        // VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
        pub(crate) fn execute(
            source: &crate::raster::RgbaImage,
            request: crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
            super::super::helpers::scalar_transform::execute(
                <$arithmetic>::default(),
                source,
                request,
            )
        }

        // VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &crate::raster::RgbaImage,
            request: crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            output: &mut crate::raster::RgbaImage,
        ) -> Result<(), crate::error::PilError> {
            super::super::helpers::scalar_transform::execute_into(
                <$arithmetic>::default(),
                source,
                request,
                output,
            )
        }

        // VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &crate::raster::RgbaImage,
            request: crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            output: &mut crate::raster::RgbaImage,
            validity: &mut [u8],
        ) -> Result<(), crate::error::PilError> {
            super::super::helpers::scalar_transform::execute_into_with_validity(
                <$arithmetic>::default(),
                source,
                request,
                output,
                validity,
            )
        }

        // VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
        pub(crate) fn apply_mesh_record(
            source: &crate::raster::RgbaImage,
            output: &mut crate::raster::RgbaImage,
            request: crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            bbox: (i64, i64, i64, i64),
            coefficients: [f64; 8],
        ) -> Result<(), crate::error::PilError> {
            super::super::helpers::scalar_transform::apply_mesh_record(
                <$arithmetic>::default(),
                source,
                output,
                request,
                bbox,
                coefficients,
            )
        }
    };
}

pub(crate) use scalar_transform_strategy;
