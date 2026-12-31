//! Architecture-specific GetBBox support and dispatch declarations.

macro_rules! declare_getbbox_avx512f_owner {
    ($module:ident, $mode:ident, $image_ty:ty, $kind:ident, $alpha_only:expr $(,)?) => {
        const GET_BBOX_ARCHITECTURES: &[
            crate::compute::registry::support::ImplementationSupport
        ] = &[crate::compute::registry::support::ImplementationSupport::cpu(
            crate::compute::registry::support::OperationId::GetBBox,
            crate::raster::Mode::$mode,
            crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[crate::compute::Architecture::Avx512F],
            crate::compute::registry::support::StrategyGuard::GetBBoxDwordAvx512F {
                bytes_per_pixel: 4,
                minimum_row_bytes: 64,
            },
        )];

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn get_bbox_mode_support() -> crate::compute::registry::support::ModeSupport {
            crate::compute::pool_cpu::ops::analysis::helpers::bbox::mode_support_with_architectures(
                crate::raster::Mode::$mode,
                crate::compute::pool_cpu::ops::analysis::helpers::bbox::GetBBoxSupportKind::$kind,
                GET_BBOX_ARCHITECTURES,
            )
        }

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn execute_getbbox(
            image: &$image_ty,
            alpha_only: bool,
            selection: crate::compute::registry::support::StrategySelection,
        ) -> Result<crate::compute::pool_cpu::ops::analysis::helpers::bbox::BBox, crate::error::PilError> {
            let implementation = selection.implementation;
            if implementation.mode != crate::raster::Mode::$mode
                || implementation.operation
                    != crate::compute::registry::support::OperationId::GetBBox
            {
                return Err(crate::error::PilError::InternalError(
                    "GetBBox strategy selection did not match its operation and mode".into(),
                ));
            }
            match implementation.architecture {
                crate::compute::Architecture::Default => Ok(
                    crate::compute::pool_cpu::ops::analysis::$module::default::getbbox_impl::execute(
                        image,
                        alpha_only,
                    ),
                ),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                crate::compute::Architecture::Avx512F => {
                    crate::compute::pool_cpu::ops::analysis::$module::avx512f::getbbox_impl::execute(
                        image,
                        alpha_only,
                        &selection,
                    )
                }
                architecture => Err(crate::error::PilError::InternalError(format!(
                    "GetBBox has no {:?} {architecture:?} strategy",
                    crate::raster::Mode::$mode,
                ))),
            }
        }
    };
}

pub(crate) use declare_getbbox_avx512f_owner;

macro_rules! declare_getbbox_u16_avx512f_owner {
    ($module:ident, $mode:ident, $image_ty:ty, $channels:expr $(,)?) => {
        const GET_BBOX_ARCHITECTURES: &[
            crate::compute::registry::support::ImplementationSupport
        ] = &[crate::compute::registry::support::ImplementationSupport::cpu(
            crate::compute::registry::support::OperationId::GetBBox,
            crate::raster::Mode::$mode,
            crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[crate::compute::Architecture::Avx512F],
            crate::compute::registry::support::StrategyGuard::GetBBoxU16Avx512F {
                channels: $channels,
                minimum_row_bytes: 64,
            },
        )];

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(crate) fn get_bbox_mode_support() -> crate::compute::registry::support::ModeSupport {
            crate::compute::pool_cpu::ops::analysis::helpers::bbox::mode_support_with_architectures(
                crate::raster::Mode::$mode,
                crate::compute::pool_cpu::ops::analysis::helpers::bbox::GetBBoxSupportKind::CoreOnly,
                GET_BBOX_ARCHITECTURES,
            )
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(crate) fn execute_getbbox(
            image: &$image_ty,
            alpha_only: bool,
            selection: crate::compute::registry::support::StrategySelection,
        ) -> Result<crate::compute::pool_cpu::ops::analysis::helpers::bbox::BBox, crate::error::PilError> {
            let implementation = selection.implementation;
            if implementation.mode != crate::raster::Mode::$mode
                || implementation.operation
                    != crate::compute::registry::support::OperationId::GetBBox
            {
                return Err(crate::error::PilError::InternalError(
                    "GetBBox strategy selection did not match its operation and mode".into(),
                ));
            }
            match implementation.architecture {
                crate::compute::Architecture::Default => Ok(
                    crate::compute::pool_cpu::ops::analysis::$module::default::getbbox_impl::execute(
                        image,
                        alpha_only,
                    ),
                ),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                crate::compute::Architecture::Avx512F => {
                    crate::compute::pool_cpu::ops::analysis::$module::avx512f::getbbox_impl::execute(
                        image,
                        alpha_only,
                        &selection,
                    )
                }
                architecture => Err(crate::error::PilError::InternalError(format!(
                    "GetBBox has no {:?} {architecture:?} strategy",
                    crate::raster::Mode::$mode,
                ))),
            }
        }
    };
}

pub(crate) use declare_getbbox_u16_avx512f_owner;

macro_rules! declare_getbbox_u16_packed_avx512f_owner {
    ($module:ident, $mode:ident, $image_ty:ty, $kind:ident, $channels:expr $(,)?) => {
        const GET_BBOX_ARCHITECTURES: &[
            crate::compute::registry::support::ImplementationSupport
        ] = &[crate::compute::registry::support::ImplementationSupport::cpu(
            crate::compute::registry::support::OperationId::GetBBox,
            crate::raster::Mode::$mode,
            crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[crate::compute::Architecture::Avx512F],
            crate::compute::registry::support::StrategyGuard::GetBBoxU16Avx512F {
                channels: $channels,
                minimum_row_bytes: 64,
            },
        )];

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn get_bbox_mode_support() -> crate::compute::registry::support::ModeSupport {
            crate::compute::pool_cpu::ops::analysis::helpers::bbox::mode_support_with_architectures(
                crate::raster::Mode::$mode,
                crate::compute::pool_cpu::ops::analysis::helpers::bbox::GetBBoxSupportKind::$kind,
                GET_BBOX_ARCHITECTURES,
            )
        }

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn execute_getbbox(
            image: &$image_ty,
            alpha_only: bool,
            selection: crate::compute::registry::support::StrategySelection,
        ) -> Result<crate::compute::pool_cpu::ops::analysis::helpers::bbox::BBox, crate::error::PilError> {
            let implementation = selection.implementation;
            if implementation.mode != crate::raster::Mode::$mode
                || implementation.operation
                    != crate::compute::registry::support::OperationId::GetBBox
            {
                return Err(crate::error::PilError::InternalError(
                    "GetBBox strategy selection did not match its operation and mode".into(),
                ));
            }
            match implementation.architecture {
                crate::compute::Architecture::Default => Ok(
                    crate::compute::pool_cpu::ops::analysis::$module::default::getbbox_impl::execute(
                        image,
                        alpha_only,
                    ),
                ),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                crate::compute::Architecture::Avx512F => {
                    crate::compute::pool_cpu::ops::analysis::$module::avx512f::getbbox_impl::execute(
                        image,
                        &selection,
                    )
                }
                architecture => Err(crate::error::PilError::InternalError(format!(
                    "GetBBox has no {:?} {architecture:?} strategy",
                    crate::raster::Mode::$mode,
                ))),
            }
        }
    };
}

pub(crate) use declare_getbbox_u16_packed_avx512f_owner;

macro_rules! declare_getbbox_f32_avx512f_owner {
    ($module:ident, $mode:ident, $image_ty:ty, $channels:expr $(,)?) => {
        const GET_BBOX_ARCHITECTURES: &[
            crate::compute::registry::support::ImplementationSupport
        ] = &[crate::compute::registry::support::ImplementationSupport::cpu(
            crate::compute::registry::support::OperationId::GetBBox,
            crate::raster::Mode::$mode,
            crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[crate::compute::Architecture::Avx512F],
            crate::compute::registry::support::StrategyGuard::GetBBoxF32Avx512F {
                channels: $channels,
                minimum_row_bytes: $channels * 16,
            },
        )];

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn get_bbox_mode_support() -> crate::compute::registry::support::ModeSupport {
            crate::compute::pool_cpu::ops::analysis::helpers::bbox::mode_support_with_architectures(
                crate::raster::Mode::$mode,
                crate::compute::pool_cpu::ops::analysis::helpers::bbox::GetBBoxSupportKind::CoreOnly,
                GET_BBOX_ARCHITECTURES,
            )
        }

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn execute_getbbox(
            image: &$image_ty,
            alpha_only: bool,
            selection: crate::compute::registry::support::StrategySelection,
        ) -> Result<crate::compute::pool_cpu::ops::analysis::helpers::bbox::BBox, crate::error::PilError> {
            let implementation = selection.implementation;
            if implementation.mode != crate::raster::Mode::$mode
                || implementation.operation
                    != crate::compute::registry::support::OperationId::GetBBox
            {
                return Err(crate::error::PilError::InternalError(
                    "GetBBox strategy selection did not match its operation and mode".into(),
                ));
            }
            match implementation.architecture {
                crate::compute::Architecture::Default => Ok(
                    crate::compute::pool_cpu::ops::analysis::$module::default::getbbox_impl::execute(
                        image,
                        alpha_only,
                    ),
                ),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                crate::compute::Architecture::Avx512F => {
                    crate::compute::pool_cpu::ops::analysis::$module::avx512f::getbbox_impl::execute(image, alpha_only, &selection)
                }
                architecture => Err(crate::error::PilError::InternalError(format!(
                    "GetBBox has no {:?} {architecture:?} strategy",
                    crate::raster::Mode::$mode,
                ))),
            }
        }
    };
}

pub(crate) use declare_getbbox_f32_avx512f_owner;

macro_rules! declare_getbbox_u8_pair_avx512f_owner {
    ($module:ident, $mode:ident, $image_ty:ty, $kind:ident, $hidden_lanes:ident $(,)?) => {
        const GET_BBOX_ARCHITECTURES: &[
            crate::compute::registry::support::ImplementationSupport
        ] = &[crate::compute::registry::support::ImplementationSupport::cpu(
            crate::compute::registry::support::OperationId::GetBBox,
            crate::raster::Mode::$mode,
            crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[crate::compute::Architecture::Avx512F],
            crate::compute::registry::support::StrategyGuard::GetBBoxU8PairAvx512F {
                minimum_row_bytes: 64,
            },
        )];

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn get_bbox_mode_support() -> crate::compute::registry::support::ModeSupport {
            crate::compute::pool_cpu::ops::analysis::helpers::bbox::mode_support_with_architectures(
                crate::raster::Mode::$mode,
                crate::compute::pool_cpu::ops::analysis::helpers::bbox::GetBBoxSupportKind::$kind,
                GET_BBOX_ARCHITECTURES,
            )
        }

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn execute_getbbox(
            image: &$image_ty,
            alpha_only: bool,
            $hidden_lanes: Option<&crate::raster::buffer::HiddenPixelLanes>,
            selection: crate::compute::registry::support::StrategySelection,
        ) -> Result<crate::compute::pool_cpu::ops::analysis::helpers::bbox::BBox, crate::error::PilError> {
            let implementation = selection.implementation;
            if implementation.mode != crate::raster::Mode::$mode
                || implementation.operation
                    != crate::compute::registry::support::OperationId::GetBBox
            {
                return Err(crate::error::PilError::InternalError(
                    "GetBBox strategy selection did not match its operation and mode".into(),
                ));
            }
            match implementation.architecture {
                crate::compute::Architecture::Default => Ok(
                    crate::compute::pool_cpu::ops::analysis::$module::default::getbbox_impl::execute(
                        image,
                        alpha_only,
                        $hidden_lanes,
                    ),
                ),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                crate::compute::Architecture::Avx512F => {
                    crate::compute::pool_cpu::ops::analysis::$module::avx512f::getbbox_impl::execute(
                        image,
                        alpha_only,
                        $hidden_lanes,
                        &selection,
                    )
                }
                architecture => Err(crate::error::PilError::InternalError(format!(
                    "GetBBox has no {:?} {architecture:?} strategy",
                    crate::raster::Mode::$mode,
                ))),
            }
        }
    };
}

pub(crate) use declare_getbbox_u8_pair_avx512f_owner;

macro_rules! declare_getbbox_byte_pixels_avx512f_owner {
    ($module:ident, $mode:ident, $image_ty:ty, $kind:ident, $bytes_per_pixel:expr $(,)?) => {
        const GET_BBOX_ARCHITECTURES: &[
            crate::compute::registry::support::ImplementationSupport
        ] = &[crate::compute::registry::support::ImplementationSupport::cpu(
            crate::compute::registry::support::OperationId::GetBBox,
            crate::raster::Mode::$mode,
            crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[crate::compute::Architecture::Avx512F],
            crate::compute::registry::support::StrategyGuard::GetBBoxBytePixelsAvx512F {
                bytes_per_pixel: $bytes_per_pixel,
                minimum_row_bytes: 64,
            },
        )];

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn get_bbox_mode_support() -> crate::compute::registry::support::ModeSupport {
            crate::compute::pool_cpu::ops::analysis::helpers::bbox::mode_support_with_architectures(
                crate::raster::Mode::$mode,
                crate::compute::pool_cpu::ops::analysis::helpers::bbox::GetBBoxSupportKind::$kind,
                GET_BBOX_ARCHITECTURES,
            )
        }

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn execute_getbbox(
            image: &$image_ty,
            alpha_only: bool,
            selection: crate::compute::registry::support::StrategySelection,
        ) -> Result<crate::compute::pool_cpu::ops::analysis::helpers::bbox::BBox, crate::error::PilError> {
            let implementation = selection.implementation;
            if implementation.mode != crate::raster::Mode::$mode
                || implementation.operation
                    != crate::compute::registry::support::OperationId::GetBBox
            {
                return Err(crate::error::PilError::InternalError(
                    "GetBBox strategy selection did not match its operation and mode".into(),
                ));
            }
            match implementation.architecture {
                crate::compute::Architecture::Default => Ok(
                    crate::compute::pool_cpu::ops::analysis::$module::default::getbbox_impl::execute(
                        image,
                        alpha_only,
                    ),
                ),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                crate::compute::Architecture::Avx512F => {
                    crate::compute::pool_cpu::ops::analysis::$module::avx512f::getbbox_impl::execute(
                        image,
                        &selection,
                    )
                }
                architecture => Err(crate::error::PilError::InternalError(format!(
                    "GetBBox has no {:?} {architecture:?} strategy",
                    crate::raster::Mode::$mode,
                ))),
            }
        }
    };
}

pub(crate) use declare_getbbox_byte_pixels_avx512f_owner;
