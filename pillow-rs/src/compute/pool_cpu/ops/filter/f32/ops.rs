use super::super::ops::inputs_for;
use crate::compute::Architecture;
use crate::compute::registry::support::{
    F32RankCompatibility, ImplementationSupport, ModeSupport, OperationId, OutputModeRule,
    RejectionKind, StrategyGuard, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

const MODE: Mode = Mode::ImageF32;
pub(in crate::compute::pool_cpu::ops::filter) const MAX_RANK_WINDOW: u32 =
    super::helpers::MAX_RANK_WINDOW;
pub(in crate::compute::pool_cpu::ops::filter) const AVX512F_MINIMUM_WIDTH: u32 = 16;
pub(in crate::compute::pool_cpu::ops::filter) const AVX512F_MAX_PIXELS: u64 = i32::MAX as u64;

// TODO(pillow-rs#3ptb): rerun F32 rank selection on native x86 hardware. The
// current x86 Architecture selector runs only prove ARM64 unavailable-hardware fallback.

// VERIFY: source=reviewed@2026-11-23; parity=pass@migration-parity-de042d8a4480460c8d2be1f284c38af6; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn rank_compatibility(
    raw: &[u8],
) -> F32RankCompatibility {
    if super::helpers::requires_default_comparator(raw) {
        F32RankCompatibility::DefaultComparator
    } else {
        F32RankCompatibility::VectorOrdering
    }
}

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
macro_rules! rank_vector_architectures {
    ($name:ident, $operation:expr) => {
        const $name: &[ImplementationSupport] = &[
            ImplementationSupport::cpu(
                $operation,
                MODE,
                Architecture::Avx512F,
                cfg!(any(target_arch = "x86", target_arch = "x86_64")),
                &[Architecture::Avx512F],
                StrategyGuard::FilterF32Avx512RankWindow {
                    max_size: MAX_RANK_WINDOW,
                    minimum_width: AVX512F_MINIMUM_WIDTH,
                    max_pixels: AVX512F_MAX_PIXELS,
                },
            ),
            ImplementationSupport::cpu(
                $operation,
                MODE,
                Architecture::Avx2,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "avx2"
                )),
                &[Architecture::Avx2],
                StrategyGuard::FilterF32RankWindow {
                    max_size: MAX_RANK_WINDOW,
                },
            ),
            ImplementationSupport::cpu(
                $operation,
                MODE,
                Architecture::Avx,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "avx",
                    not(target_feature = "avx2")
                )),
                &[Architecture::Avx],
                StrategyGuard::FilterF32RankWindow {
                    max_size: MAX_RANK_WINDOW,
                },
            ),
            ImplementationSupport::cpu(
                $operation,
                MODE,
                Architecture::Sse2,
                cfg!(all(
                    any(target_arch = "x86", target_arch = "x86_64"),
                    target_feature = "sse2",
                    not(target_feature = "avx")
                )),
                &[Architecture::Sse2],
                StrategyGuard::FilterF32RankWindow {
                    max_size: MAX_RANK_WINDOW,
                },
            ),
            ImplementationSupport::cpu(
                $operation,
                MODE,
                Architecture::Neon,
                cfg!(all(target_arch = "aarch64", target_feature = "neon")),
                &[Architecture::Neon],
                StrategyGuard::FilterF32RankWindow {
                    max_size: MAX_RANK_WINDOW,
                },
            ),
            ImplementationSupport::cpu(
                $operation,
                MODE,
                Architecture::WasmSimd128,
                cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
                &[Architecture::WasmSimd128],
                StrategyGuard::FilterF32RankWindow {
                    max_size: MAX_RANK_WINDOW,
                },
            ),
        ];
    };
}

rank_vector_architectures!(MEDIAN_ARCHITECTURES, OperationId::MedianFilter);
rank_vector_architectures!(MAX_ARCHITECTURES, OperationId::MaxFilter);
rank_vector_architectures!(MIN_ARCHITECTURES, OperationId::MinFilter);
rank_vector_architectures!(RANK_ARCHITECTURES, OperationId::RankFilter);

/// Reports whether a compiled F32 rank vector architecture is available to
/// this CPU context.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn has_rank_vector_architecture(
    context: &crate::compute::ExecutionContext,
) -> bool {
    MEDIAN_ARCHITECTURES.iter().any(|implementation| {
        implementation.id.backend == context.backend()
            && implementation.compiled
            && context.permits_architecture(implementation.id.architecture)
            && context.supports_architecture(implementation.id.architecture)
            && implementation
                .requires
                .iter()
                .all(|&architecture| context.supports_architecture(architecture))
    })
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn rejected(mode: Mode) -> ModeSupport {
    ModeSupport::Rejected {
        mode,
        reason: "image has wrong mode",
        kind: RejectionKind::ValueError,
    }
}

// VERIFY: source=reviewed@2026-11-23; parity=pass@migration-parity-de042d8a4480460c8d2be1f284c38af6; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn support(operation: OperationId) -> ModeSupport {
    match operation {
        OperationId::Filter3x3 => rejected(Mode::ImageF32),
        OperationId::Filter5x5 => rejected(Mode::ImageF32),
        OperationId::GaussianBlur => rejected(Mode::ImageF32),
        OperationId::BoxBlur => rejected(Mode::ImageF32),
        OperationId::BoxBlurXY => rejected(Mode::ImageF32),
        OperationId::MedianFilter => ModeSupport::cpu(
            OperationId::MedianFilter,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::MedianFilter),
            MEDIAN_ARCHITECTURES,
        ),
        OperationId::MaxFilter => ModeSupport::cpu(
            OperationId::MaxFilter,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::MaxFilter),
            MAX_ARCHITECTURES,
        ),
        OperationId::MinFilter => ModeSupport::cpu(
            OperationId::MinFilter,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::MinFilter),
            MIN_ARCHITECTURES,
        ),
        OperationId::RankFilter => ModeSupport::cpu(
            OperationId::RankFilter,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::RankFilter),
            RANK_ARCHITECTURES,
        ),
        _ => ModeSupport::Rejected {
            mode: MODE,
            reason: "non-filter operation reached filter mode strategy",
            kind: crate::compute::registry::support::RejectionKind::InternalError,
        },
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn execute(
    image: &DynamicImage,
    request: super::super::ops::FilterRequest,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageF32(image) = image else {
        return Err(PilError::InternalError(
            "prepared F32 filter strategy received a mismatched raster variant".into(),
        ));
    };
    let (size, rank, _operation) = match request {
        super::super::ops::FilterRequest::MedianFilter { size } => (
            size,
            size.saturating_mul(size) / 2,
            OperationId::MedianFilter,
        ),
        super::super::ops::FilterRequest::MaxFilter { size } => (
            size,
            size.saturating_mul(size).saturating_sub(1),
            OperationId::MaxFilter,
        ),
        super::super::ops::FilterRequest::MinFilter { size } => (size, 0, OperationId::MinFilter),
        super::super::ops::FilterRequest::RankFilter { size, rank } => {
            (size, rank, OperationId::RankFilter)
        }
        _ => return super::default::execute(image, request),
    };
    match selection.implementation.architecture {
        Architecture::Default => super::default::execute(image, request),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => {
            super::avx512f::rank_impl::execute(image, size, rank, _operation, selection)
        }
        Architecture::Avx2
        | Architecture::Avx
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => {
            let output = super::helpers::execute_rank_vector(
                image.as_raw(),
                image.width(),
                image.height(),
                size,
                rank,
            )?;
            RgbaImage::from_raw(image.width(), image.height(), output)
                .map(DynamicImage::ImageF32)
                .ok_or_else(|| {
                    PilError::ValueError("rank output buffer does not match F mode".into())
                })
        }
        _ => Err(PilError::InternalError(
            "filter selected an unowned F architecture".into(),
        )),
    }
}
