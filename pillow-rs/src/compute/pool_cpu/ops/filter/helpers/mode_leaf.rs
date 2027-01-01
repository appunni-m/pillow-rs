//! Exact-mode native-byte filter leaves.

/// Copy a native filter identity through the shared vector-copy path and
/// publish the same operation receipt as the archived architecture adapter.
// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_native_filter_identity_copy(
    raw: &[u8],
) -> Result<Vec<u8>, crate::error::PilError> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(raw.len())
        .map_err(|error| crate::error::PilError::MemoryError(error.to_string()))?;
    output.resize(raw.len(), 0);
    let (vector_blocks, scalar_tail) =
        crate::compute::pool_cpu::helpers::bytes::vector_copy::copy_native_bytes(raw, &mut output)
            .ok_or_else(|| {
                crate::error::PilError::InternalError(
                    "native filter identity copy buffer mismatch".into(),
                )
            })?;
    crate::compute::record_pipeline_operation_path("native-copy");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn record_filter3x3_vector_work(vector_blocks: u64, scalar_tail: u64) {
    crate::compute::record_pipeline_operation_path("vector");
    if vector_blocks != 0 {
        crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    }
    if scalar_tail != 0 {
        crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallback; parity=pending; benchmark=pending
pub(crate) fn execute_native_filter3x3_bytes<
    const CHANNELS: usize,
    const UNIFORM_SHORTCUT: bool,
    const LA_SPECIAL: bool,
>(
    raw: &[u8],
    width: u32,
    height: u32,
    kernel: &[f32; 9],
    scale: f32,
    offset: f32,
) -> Result<Vec<u8>, crate::error::PilError> {
    let specialized = if LA_SPECIAL {
        crate::compute::pool_cpu::ops::filter::helpers::execute_filter3x3_la_binomial_bytes(
            raw, width, height, kernel, scale, offset,
        )
    } else {
        None
    };
    match specialized {
        Some(output) => Ok(output),
        None => crate::compute::pool_cpu::ops::filter::helpers::execute_filter3x3_native_bytes(
            raw,
            width,
            height,
            CHANNELS,
            kernel,
            scale,
            offset,
            UNIFORM_SHORTCUT,
        ),
    }
}

/// Borrow the declared pixels of a native filter input.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn logical_filter_bytes(
    raw: &[u8],
    width: u32,
    height: u32,
    channels: usize,
) -> Result<&[u8], crate::error::PilError> {
    let channels = u8::try_from(channels).map_err(|_| {
        crate::error::PilError::InternalError("filter channel count overflowed".into())
    })?;
    let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, channels)?;
    raw.get(..dimensions.total_bytes()).ok_or_else(|| {
        crate::error::PilError::InternalError("filter input storage is too short".into())
    })
}

macro_rules! native_filter_mode_leaf {
    (
        $variant:ident,
        $carrier:ident,
        $channels:expr,
        $uniform_shortcut:expr,
        $la_special:expr,
        $filter5x5_impl:path
    ) => {
        // VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
        pub(crate) fn execute(
            image: &crate::raster::DynamicImage,
            request: $crate::compute::pool_cpu::ops::filter::ops::FilterRequest,
        ) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
            use $crate::compute::pool_cpu::ops::filter::helpers::{
                execute_native_bytes_filter, execute_native_filter3x3_bytes,
            };

            let $crate::raster::DynamicImage::$variant(input) = image else {
                return Err($crate::error::PilError::InternalError(
                    "filter mode strategy received a mismatched raster variant".into(),
                ));
            };

            let raw = $crate::compute::pool_cpu::ops::filter::helpers::logical_filter_bytes(
                input.as_raw(),
                input.width(),
                input.height(),
                $channels,
            )?;
            match request {
                $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter3x3 {
                    kernel,
                    scale,
                    offset,
                } => {
                    let output = execute_native_filter3x3_bytes::<
                        $channels,
                        $uniform_shortcut,
                        $la_special,
                    >(
                        raw, input.width(), input.height(), &kernel, scale, offset
                    )?;
                    $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                        .map($crate::raster::DynamicImage::$variant)
                        .ok_or_else(|| {
                            $crate::error::PilError::ValueError(
                                "filter output buffer does not match its mode".into(),
                            )
                        })
                }
                $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter5x5 {
                    kernel,
                    scale,
                    offset,
                } => {
                    let output = ($filter5x5_impl)(
                        raw,
                        input.width() as usize,
                        input.height() as usize,
                        $channels,
                        &kernel,
                        scale,
                        offset,
                    )?;
                    $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                        .map($crate::raster::DynamicImage::$variant)
                        .ok_or_else(|| {
                            $crate::error::PilError::ValueError(
                                "filter output buffer does not match its mode".into(),
                            )
                        })
                }
                request => {
                    let output = execute_native_bytes_filter(
                        raw,
                        input.width() as usize,
                        input.height() as usize,
                        $channels,
                        $crate::raster::Mode::$variant,
                        request,
                    )?;
                    let Some(output) = output else {
                        return Ok(crate::raster::DynamicImage::$variant(
                            input.try_clone_owned()?,
                        ));
                    };
                    $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                        .map($crate::raster::DynamicImage::$variant)
                        .ok_or_else(|| {
                            $crate::error::PilError::ValueError(
                                "filter output buffer does not match its mode".into(),
                            )
                        })
                }
            }
        }
    };
}

pub(crate) use native_filter_mode_leaf;

macro_rules! native_filter3x3_architectures {
    ($mode:expr, $channels:expr) => {
        const FILTER3X3_ARCHITECTURES: &[$crate::compute::registry::support::ImplementationSupport] = &[
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::Avx2Fma,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "avx2",
                    target_feature = "fma"
                )),
                &[$crate::compute::Architecture::Avx2Fma],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::Avx2,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "avx2",
                    not(target_feature = "fma")
                )),
                &[$crate::compute::Architecture::Avx2],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::AvxFma,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "avx",
                    target_feature = "fma",
                    not(target_feature = "avx2")
                )),
                &[$crate::compute::Architecture::AvxFma],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::Avx,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "avx",
                    not(target_feature = "avx2"),
                    not(target_feature = "fma")
                )),
                &[$crate::compute::Architecture::Avx],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::Sse2,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "sse2",
                    not(target_feature = "avx")
                )),
                &[$crate::compute::Architecture::Sse2],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::Neon,
                cfg!(all(target_arch = "aarch64", target_feature = "neon")),
                &[$crate::compute::Architecture::Neon],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter3x3,
                $mode,
                $crate::compute::Architecture::WasmSimd128,
                cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
                &[$crate::compute::Architecture::WasmSimd128],
                $crate::compute::registry::support::StrategyGuard::Filter3x3NativeBytesVectorizable {
                    channels: $channels,
                },
            ),
        ];
    };
}

pub(crate) use native_filter3x3_architectures;

macro_rules! native_filter5x5_architectures {
    ($mode:expr, $channels:expr) => {
        const FILTER5X5_ARCHITECTURES: &[$crate::compute::registry::support::ImplementationSupport] = &[
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::Avx2Fma,
                cfg!(all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "avx2", target_feature = "fma")),
                &[$crate::compute::Architecture::Avx2Fma],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::Avx2,
                cfg!(all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "avx2", not(target_feature = "fma"))),
                &[$crate::compute::Architecture::Avx2],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::AvxFma,
                cfg!(all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "avx", target_feature = "fma", not(target_feature = "avx2"))),
                &[$crate::compute::Architecture::AvxFma],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::Avx,
                cfg!(all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "avx", not(target_feature = "avx2"), not(target_feature = "fma"))),
                &[$crate::compute::Architecture::Avx],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::Sse2,
                cfg!(all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2", not(target_feature = "avx"))),
                &[$crate::compute::Architecture::Sse2],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::Neon,
                cfg!(all(target_arch = "aarch64", target_feature = "neon")),
                &[$crate::compute::Architecture::Neon],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
            $crate::compute::registry::support::ImplementationSupport::cpu(
                $crate::compute::registry::support::OperationId::Filter5x5,
                $mode,
                $crate::compute::Architecture::WasmSimd128,
                cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
                &[$crate::compute::Architecture::WasmSimd128],
                $crate::compute::registry::support::StrategyGuard::Filter5x5NativeBytesVectorizable { channels: $channels },
            ),
        ];
    };
}

pub(crate) use native_filter5x5_architectures;

macro_rules! native_filter5x5_mode_fast_path {
    (none, $raw:expr, $width:expr, $height:expr, $kernel:expr, $scale:expr, $offset:expr) => {
        None::<Vec<u8>>
    };
    (rgb, $raw:expr, $width:expr, $height:expr, $kernel:expr, $scale:expr, $offset:expr) => {
        $crate::compute::pool_cpu::ops::filter::helpers::execute_filter5x5_rgb_vector_fast_path(
            $raw, $width, $height, $kernel, $scale, $offset,
        )
    };
    (la, $raw:expr, $width:expr, $height:expr, $kernel:expr, $scale:expr, $offset:expr) => {
        $crate::compute::pool_cpu::ops::filter::luma_a8::helpers::filter5x5::execute_special(
            $raw, $width, $height, $kernel, $scale, $offset,
        )
    };
    (luma, $raw:expr, $width:expr, $height:expr, $kernel:expr, $scale:expr, $offset:expr) => {
        $crate::compute::pool_cpu::ops::filter::luma8::helpers::execute_special(
            $raw, $width, $height, $kernel, $scale, $offset,
        )
    };
}

pub(crate) use native_filter5x5_mode_fast_path;

macro_rules! native_filter5x5_arch_leaf {
    ($variant:ident, $carrier:ident, $channels:expr) => {
        $crate::compute::pool_cpu::ops::filter::helpers::native_filter5x5_arch_leaf!(
            @impl, $variant, $carrier, $channels, none
        );
    };
    ($variant:ident, $carrier:ident, $channels:expr, $special:ident) => {
        $crate::compute::pool_cpu::ops::filter::helpers::native_filter5x5_arch_leaf!(
            @impl, $variant, $carrier, $channels, $special
        );
    };
    (@impl, $variant:ident, $carrier:ident, $channels:expr, $special:ident) => {
        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(super) fn execute_filter5x5_small_uniform(
            image: &crate::raster::DynamicImage,
            request: $crate::compute::pool_cpu::ops::filter::ops::FilterRequest,
        ) -> Result<Option<crate::raster::DynamicImage>, $crate::error::PilError> {
            let $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter5x5 {
                kernel,
                scale,
                offset,
            } = request
            else {
                return Err($crate::error::PilError::InternalError(
                    "small-uniform Filter5x5 strategy received another filter request".into(),
                ));
            };
            let $crate::raster::DynamicImage::$variant(input) = image else {
                return Err($crate::error::PilError::InternalError(
                    "small-uniform Filter5x5 strategy received a mismatched raster variant".into(),
                ));
            };
            let raw = $crate::compute::pool_cpu::ops::filter::helpers::logical_filter_bytes(
                input.as_raw(), input.width(), input.height(), $channels,
            )?;
            let Some(output) =
                $crate::compute::pool_cpu::ops::filter::helpers::execute_filter5x5_small_uniform_bytes(
                    raw,
                    input.width(),
                    input.height(),
                    $channels,
                    &kernel,
                    scale,
                    offset,
                )
            else {
                return Ok(None);
            };
            $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                .map($crate::raster::DynamicImage::$variant)
                .map(Some)
                .ok_or_else(|| {
                    $crate::error::PilError::ValueError(
                        "filter output buffer does not match its mode".into(),
                    )
                })
        }

        // VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
        pub(super) fn execute_filter5x5_vectorized(
            image: &crate::raster::DynamicImage,
            request: $crate::compute::pool_cpu::ops::filter::ops::FilterRequest,
        ) -> Result<crate::raster::DynamicImage, $crate::error::PilError> {
            if !matches!(
                request,
                $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter5x5 { .. }
            ) {
                return Err($crate::error::PilError::InternalError(
                    "vector Filter5x5 strategy received another filter request".into(),
                ));
            }
            let $crate::raster::DynamicImage::$variant(input) = image else {
                return Err($crate::error::PilError::InternalError(
                    "vector Filter5x5 strategy received a mismatched raster variant".into(),
                ));
            };
            execute_filter5x5_vectorized_typed(input, request)
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(super) fn execute_filter5x5_vectorized_typed(
            input: &$crate::raster::$carrier,
            request: $crate::compute::pool_cpu::ops::filter::ops::FilterRequest,
        ) -> Result<crate::raster::DynamicImage, $crate::error::PilError> {
            let $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter5x5 {
                kernel,
                scale,
                offset,
            } = request
            else {
                return Err($crate::error::PilError::InternalError(
                    "vector Filter5x5 strategy received another filter request".into(),
                ));
            };
            let raw = $crate::compute::pool_cpu::ops::filter::helpers::logical_filter_bytes(
                input.as_raw(), input.width(), input.height(), $channels,
            )?;
            if input.width() < 5 || input.height() < 5 {
                let output = $crate::compute::pool_cpu::ops::filter::helpers::execute_native_filter_identity_copy(
                    raw,
                )?;
                return $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                    .map($crate::raster::DynamicImage::$variant)
                    .ok_or_else(|| {
                        $crate::error::PilError::InternalError(
                            "native Filter5x5 identity output does not match its mode".into(),
                        )
                    });
            }
            let output = if let Some(output) =
                $crate::compute::pool_cpu::ops::filter::helpers::native_filter5x5_mode_fast_path!(
                    $special,
                    raw,
                    input.width(),
                    input.height(),
                    &kernel,
                    scale,
                    offset
                )
            {
                output
            } else {
                let normalized = std::array::from_fn(|index| kernel[index] / scale);
                let mut output =
                    $crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes(
                        raw,
                    )?;
                let (vector_blocks, scalar_tail) =
                    $crate::compute::pool_cpu::ops::filter::helpers::apply_filter5x5_vector(
                        raw,
                        &mut output,
                        input.width() as usize,
                        input.height() as usize,
                        $channels,
                        &normalized,
                        offset + 0.5,
                    )
                    .ok_or_else(|| {
                        $crate::error::PilError::ValueError(
                            "filter output buffer does not match its mode".into(),
                        )
                    })?;
                $crate::compute::record_pipeline_operation_path("vector");
                if vector_blocks != 0 {
                    $crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
                }
                if scalar_tail != 0 {
                    $crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
                }
                output
            };
            $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                .map($crate::raster::DynamicImage::$variant)
                .ok_or_else(|| {
                    $crate::error::PilError::ValueError(
                        "filter output buffer does not match its mode".into(),
                    )
                })
        }
    };
}

pub(crate) use native_filter5x5_arch_leaf;

macro_rules! native_filter5x5_arch_dispatch {
    ($architecture:expr, $image:expr, $request:expr, $default:path, $vectorized:path) => {{
        match $architecture {
            $crate::compute::Architecture::Default => $default($image, $request),
            $crate::compute::Architecture::Sse2
            | $crate::compute::Architecture::Avx
            | $crate::compute::Architecture::AvxFma
            | $crate::compute::Architecture::Avx2
            | $crate::compute::Architecture::Avx2Fma
            | $crate::compute::Architecture::Neon
            | $crate::compute::Architecture::WasmSimd128 => $vectorized($image, $request),
            _ => Err($crate::error::PilError::InternalError(
                "filter selected an unowned Filter5x5 architecture".into(),
            )),
        }
    }};
}

pub(crate) use native_filter5x5_arch_dispatch;

// VERIFY: source=reviewed@2026-12-07; allocation=fallback; parity=pending; benchmark=pending
pub(crate) fn execute_filter3x3_vectorized_bytes<const CHANNELS: usize, const LA_BINOMIAL: bool>(
    raw: &[u8],
    width: u32,
    height: u32,
    kernel: &[f32; 9],
    scale: f32,
    offset: f32,
) -> Result<Vec<u8>, crate::error::PilError> {
    let la_binomial = if LA_BINOMIAL {
        crate::compute::pool_cpu::ops::filter::helpers::execute_filter3x3_la_binomial_vector_bytes(
            raw, width, height, kernel, scale, offset,
        )
    } else {
        None
    };
    if let Some((output, vector_blocks, scalar_tail)) = la_binomial {
        crate::compute::pool_cpu::ops::filter::helpers::record_filter3x3_vector_work(
            vector_blocks,
            scalar_tail,
        );
        return Ok(output);
    }
    if let Some(output) =
        crate::compute::pool_cpu::ops::filter::helpers::execute_filter3x3_small_uniform_bytes(
            raw, width, height, CHANNELS, kernel, scale, offset,
        )
    {
        let first_interior = (width as usize + 1) * CHANNELS;
        if raw[..CHANNELS] == output[first_interior..first_interior + CHANNELS] {
            crate::compute::record_pipeline_operation_path("native-copy");
        } else {
            crate::compute::record_pipeline_operation_path("scalar-control");
        }
        return Ok(output);
    }

    let normalized = std::array::from_fn(|index| kernel[index] / scale);
    let mut output = crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes(raw)?;
    let (vector_blocks, scalar_tail) =
        crate::compute::pool_cpu::ops::filter::helpers::apply_filter3x3_vector(
            raw,
            &mut output,
            width as usize,
            height as usize,
            CHANNELS,
            &normalized,
            offset + 0.5,
        )
        .ok_or_else(|| {
            crate::error::PilError::ValueError(
                "filter output buffer does not match its mode".into(),
            )
        })?;
    crate::compute::pool_cpu::ops::filter::helpers::record_filter3x3_vector_work(
        vector_blocks,
        scalar_tail,
    );
    Ok(output)
}

macro_rules! native_filter3x3_arch_leaf {
    ($variant:ident, $carrier:ident, $channels:expr) => {
        $crate::compute::pool_cpu::ops::filter::helpers::native_filter3x3_arch_leaf!(
            @impl, $variant, $carrier, $channels, false
        );
    };
    ($variant:ident, $carrier:ident, $channels:expr, $la_binomial:expr) => {
        $crate::compute::pool_cpu::ops::filter::helpers::native_filter3x3_arch_leaf!(
            @impl, $variant, $carrier, $channels, $la_binomial
        );
    };
    (@impl, $variant:ident, $carrier:ident, $channels:expr, $la_binomial:expr) => {
        // VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
        pub(super) fn execute_filter3x3_vectorized(
            image: &crate::raster::DynamicImage,
            request: $crate::compute::pool_cpu::ops::filter::ops::FilterRequest,
        ) -> Result<crate::raster::DynamicImage, $crate::error::PilError> {
            if !matches!(
                request,
                $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter3x3 { .. }
            ) {
                return Err($crate::error::PilError::InternalError(
                    "vector Filter3x3 strategy received another filter request".into(),
                ));
            }
            let $crate::raster::DynamicImage::$variant(input) = image else {
                return Err($crate::error::PilError::InternalError(
                    "vector Filter3x3 strategy received a mismatched raster variant".into(),
                ));
            };
            execute_filter3x3_vectorized_typed(input, request)
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(super) fn execute_filter3x3_vectorized_typed(
            input: &$crate::raster::$carrier,
            request: $crate::compute::pool_cpu::ops::filter::ops::FilterRequest,
        ) -> Result<crate::raster::DynamicImage, $crate::error::PilError> {
            let $crate::compute::pool_cpu::ops::filter::ops::FilterRequest::Filter3x3 {
                kernel,
                scale,
                offset,
            } = request
            else {
                return Err($crate::error::PilError::InternalError(
                    "vector Filter3x3 strategy received another filter request".into(),
                ));
            };
            let raw = $crate::compute::pool_cpu::ops::filter::helpers::logical_filter_bytes(
                input.as_raw(), input.width(), input.height(), $channels,
            )?;
            if input.width() < 3 || input.height() < 3 {
                let output = $crate::compute::pool_cpu::ops::filter::helpers::execute_native_filter_identity_copy(
                    raw,
                )?;
                return $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                    .map($crate::raster::DynamicImage::$variant)
                    .ok_or_else(|| {
                        $crate::error::PilError::InternalError(
                            "native Filter3x3 identity output does not match its mode".into(),
                        )
                    });
            }
            let output =
                $crate::compute::pool_cpu::ops::filter::helpers::execute_filter3x3_vectorized_bytes::<
                    $channels,
                    $la_binomial,
                >(raw, input.width(), input.height(), &kernel, scale, offset)?;
            $crate::raster::$carrier::from_raw(input.width(), input.height(), output)
                .map($crate::raster::DynamicImage::$variant)
                .ok_or_else(|| {
                    $crate::error::PilError::ValueError(
                        "filter output buffer does not match its mode".into(),
                    )
                })
        }
    };
}

pub(crate) use native_filter3x3_arch_leaf;
