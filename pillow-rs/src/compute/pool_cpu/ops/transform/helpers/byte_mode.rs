//! Small generator for exact byte-mode Default Transform wrappers.

macro_rules! byte_mode_default {
    ($variant:ident, $image:ty, $channels:literal, $force_nearest:literal, $alpha:literal, $kernel:ident, $shape_error:literal) => {
        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        pub(crate) fn execute(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            let bytes = $crate::compute::pool_cpu::ops::transform::helpers::byte::execute::<
                $channels,
                $force_nearest,
                $alpha,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::byte::AffineNearestKernel::$kernel,
            )?;
            let output = <$image>::from_raw(request.width, request.height, bytes).ok_or_else(|| {
                $crate::error::PilError::InternalError($shape_error.into())
            })?;
            Ok($crate::raster::DynamicImage::$variant(output))
        }

        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::byte::execute_into::<
                $channels,
                $force_nearest,
                $alpha,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::byte::AffineNearestKernel::$kernel,
                destination.as_mut(),
            )
        }

        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::byte::execute_into_with_validity::<
                $channels,
                $force_nearest,
                $alpha,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::byte::AffineNearestKernel::$kernel,
                destination.as_mut(),
                Some(validity),
            )
        }

    };
}

pub(crate) use byte_mode_default;

macro_rules! byte_mode_mesh_record {
    ($image:ty, $channels:literal, $alpha:literal) => {
        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        pub(crate) fn apply_mesh_record(
            source: &$image,
            destination: &mut $image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            box_coordinates: (i64, i64, i64, i64),
            coefficients: [f64; 8],
            source_scratch: &mut Vec<u8>,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::byte::apply_mesh_record::<
                $channels,
                $alpha,
            >(
                source.as_raw(),
                source.dimensions(),
                destination.as_mut(),
                request,
                box_coordinates,
                coefficients,
                source_scratch,
            )?;
            if $alpha && !matches!(request.filter, $crate::pipeline::ResampleFilter::Nearest) {
                $crate::compute::pool_cpu::ops::transform::helpers::alpha::unpremultiply_region(
                    destination.as_mut(),
                    $channels,
                    (request.width, request.height),
                    box_coordinates,
                );
            }
            Ok(())
        }
    };
}

pub(crate) use byte_mode_mesh_record;

macro_rules! byte_mode_nearest {
    ($variant:ident, $image:ty, $channels:literal, $mode_name:literal, $shape_error:literal) => {
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute<const SEPARATE: bool>(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            let bytes = $crate::compute::pool_cpu::ops::transform::helpers::byte_nearest::execute::<
                $channels, SEPARATE,
            >(source.as_raw(), source.dimensions(), request)?;
            let output = <$image>::from_raw(request.width, request.height, bytes)
                .ok_or_else(|| $crate::error::PilError::InternalError($shape_error.into()))?;
            Ok($crate::raster::DynamicImage::$variant(output))
        }

        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into<const SEPARATE: bool>(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::byte_nearest::execute_into::<
                $channels, SEPARATE,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                destination.as_mut(),
            )
        }

        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity<const SEPARATE: bool>(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::byte_nearest::execute_into_with_validity::<
                $channels, SEPARATE,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                destination.as_mut(),
                validity,
            )
        }
    };
}

pub(crate) use byte_mode_nearest;

macro_rules! byte_mode_nearest_arch {
    ($image:ty, $separate:literal) => {
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            super::super::helpers::transform_impl::execute::<$separate>(source, request)
        }
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
        ) -> Result<(), $crate::error::PilError> {
            super::super::helpers::transform_impl::execute_into::<$separate>(
                source,
                request,
                destination,
            )
        }
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            super::super::helpers::transform_impl::execute_into_with_validity::<$separate>(
                source,
                request,
                destination,
                validity,
            )
        }
    };
}
pub(crate) use byte_mode_nearest_arch;

macro_rules! byte_mode_vector {
    ($variant:ident, $image:ty, $channels:literal, $alpha:literal, $mode_name:literal, $shape_error:literal) => {
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute<const FUSED: bool, const SEPARATE: bool>(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            let bytes = if matches!(request.method, $crate::pipeline::TransformMethod::Affine)
                && matches!(request.filter, $crate::pipeline::ResampleFilter::Bilinear)
            {
                $crate::compute::pool_cpu::ops::transform::helpers::vector_affine_bilinear::execute::<
                    $channels,
                    $alpha,
                    FUSED,
                >(source.as_raw(), source.dimensions(), request)?
            } else {
                $crate::compute::pool_cpu::ops::transform::helpers::byte_nearest::execute::<
                    $channels, SEPARATE,
                >(source.as_raw(), source.dimensions(), request)?
            };
            let output = <$image>::from_raw(request.width, request.height, bytes).ok_or_else(|| {
                $crate::error::PilError::InternalError($shape_error.into())
            })?;
            Ok($crate::raster::DynamicImage::$variant(output))
        }

        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into<const FUSED: bool, const SEPARATE: bool>(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
        ) -> Result<(), $crate::error::PilError> {
            if matches!(request.method, $crate::pipeline::TransformMethod::Affine)
                && matches!(request.filter, $crate::pipeline::ResampleFilter::Bilinear)
            {
                $crate::compute::pool_cpu::ops::transform::helpers::vector_affine_bilinear::execute_into::<
                    $channels,
                    $alpha,
                    FUSED,
                >(
                    source.as_raw(),
                    source.dimensions(),
                    request,
                    destination.as_mut(),
                )
            } else {
                $crate::compute::pool_cpu::ops::transform::helpers::byte_nearest::execute_into::<
                    $channels, SEPARATE,
                >(
                    source.as_raw(),
                    source.dimensions(),
                    request,
                    destination.as_mut(),
                )
            }
        }

        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity<const FUSED: bool, const SEPARATE: bool>(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            if matches!(request.method, $crate::pipeline::TransformMethod::Affine)
                && matches!(request.filter, $crate::pipeline::ResampleFilter::Bilinear)
            {
                $crate::compute::pool_cpu::ops::transform::helpers::vector_affine_bilinear::execute_into_with_validity::<
                    $channels,
                    $alpha,
                    FUSED,
                >(
                    source.as_raw(),
                    source.dimensions(),
                    request,
                    destination.as_mut(),
                    validity,
                )
            } else {
                $crate::compute::pool_cpu::ops::transform::helpers::byte_nearest::execute_into_with_validity::<
                    $channels, SEPARATE,
                >(
                    source.as_raw(),
                    source.dimensions(),
                    request,
                    destination.as_mut(),
                    validity,
                )
            }
        }

    };
}

pub(crate) use byte_mode_vector;

// Each architecture owner fixes the coordinate policy before entering the shared loop.
macro_rules! byte_mode_vector_arch {
    ($image:ty, $fused:literal, $separate:literal) => {
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            super::super::helpers::transform_impl::execute::<$fused, $separate>(source, request)
        }
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
        ) -> Result<(), $crate::error::PilError> {
            super::super::helpers::transform_impl::execute_into::<$fused, $separate>(
                source,
                request,
                destination,
            )
        }
        // VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            super::super::helpers::transform_impl::execute_into_with_validity::<$fused, $separate>(
                source,
                request,
                destination,
                validity,
            )
        }
    };
}
pub(crate) use byte_mode_vector_arch;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
macro_rules! byte_mode_vector_avx512f {
    ($variant:ident, $image:ty, $channels:literal, $alpha:literal, $shape_error:literal) => {
        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(crate) fn execute(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            selection: &$crate::compute::registry::support::StrategySelection,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            let bytes = $crate::compute::pool_cpu::ops::transform::helpers::vector_affine_bilinear::execute_avx512f::<
                $channels,
                $alpha,
            >(source.as_raw(), source.dimensions(), request, selection)?;
            let output = <$image>::from_raw(request.width, request.height, bytes).ok_or_else(|| {
                $crate::error::PilError::InternalError($shape_error.into())
            })?;
            Ok($crate::raster::DynamicImage::$variant(output))
        }

        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            selection: &$crate::compute::registry::support::StrategySelection,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::vector_affine_bilinear::execute_into_avx512f::<
                $channels,
                $alpha,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                destination.as_mut(),
                selection,
            )
        }

        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &$image,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $image,
            validity: &mut [u8],
            selection: &$crate::compute::registry::support::StrategySelection,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::vector_affine_bilinear::execute_into_with_validity_avx512f::<
                $channels,
                $alpha,
            >(
                source.as_raw(),
                source.dimensions(),
                request,
                destination.as_mut(),
                validity,
                selection,
            )
        }
    };
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) use byte_mode_vector_avx512f;

macro_rules! luma16_mode_default_into {
    ($variant:ident, $order:ident, $mode_name:literal) => {
        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::luma16::execute_into(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::luma16::ByteOrder::$order,
                destination.as_mut(),
            )
        }

        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::luma16::execute_into_with_validity(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::luma16::ByteOrder::$order,
                destination.as_mut(),
                validity,
            )
        }
    };
}

pub(crate) use luma16_mode_default_into;

macro_rules! luma16_mode_vector {
    ($variant:ident, $order:ident, $mode_name:literal, $shape_error:literal) => {
        // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
        pub(crate) fn execute<const FUSED: bool>(
            input: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            let samples =
                $crate::compute::pool_cpu::ops::transform::helpers::vector_luma16::execute::<FUSED>(
                    input.as_raw(),
                    input.dimensions(),
                    request,
                    $crate::compute::pool_cpu::ops::transform::helpers::luma16::ByteOrder::$order,
                )?;
            let output =
                $crate::raster::ImageBuffer::from_raw(request.width, request.height, samples)
                    .ok_or_else(|| $crate::error::PilError::InternalError($shape_error.into()))?;
            Ok($crate::raster::DynamicImage::$variant(output))
        }

        // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into<const FUSED: bool>(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::vector_luma16::execute_into::<FUSED>(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::luma16::ByteOrder::$order,
                destination.as_mut(),
            )
        }

        // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity<const FUSED: bool>(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            $crate::compute::pool_cpu::ops::transform::helpers::vector_luma16::execute_into_with_validity::<FUSED>(
                source.as_raw(),
                source.dimensions(),
                request,
                $crate::compute::pool_cpu::ops::transform::helpers::luma16::ByteOrder::$order,
                destination.as_mut(),
                validity,
            )
        }
    };
}

pub(crate) use luma16_mode_vector;

macro_rules! luma16_mode_vector_arch {
    ($fused:literal) => {
        // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
        pub(crate) fn execute(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            super::super::helpers::transform_impl::execute::<$fused>(source, request)
        }
        // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
        ) -> Result<(), $crate::error::PilError> {
            super::super::helpers::transform_impl::execute_into::<$fused>(
                source,
                request,
                destination,
            )
        }
        // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
        pub(crate) fn execute_into_with_validity(
            source: &$crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            request: $crate::compute::pool_cpu::ops::transform::ops::TransformRequest<'_>,
            destination: &mut $crate::raster::ImageBuffer<$crate::raster::Luma<u16>, Vec<u16>>,
            validity: &mut [u8],
        ) -> Result<(), $crate::error::PilError> {
            super::super::helpers::transform_impl::execute_into_with_validity::<$fused>(
                source,
                request,
                destination,
                validity,
            )
        }
    };
}
pub(crate) use luma16_mode_vector_arch;
