use super::super::ops::{core_only, inputs_for, pillow_kernel};
use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(super) const MODE: Mode = Mode::ImageRgbPremultiplied8;

static MAX_FILTER_ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_filter_architectures(
        OperationId::MaxFilter,
        MODE,
        crate::compute::registry::support::StrategyGuard::FilterNativeByteExtrema { channels: 4 },
    );
static MIN_FILTER_ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_filter_architectures(
        OperationId::MinFilter,
        MODE,
        crate::compute::registry::support::StrategyGuard::FilterNativeByteExtrema { channels: 4 },
    );
static MEDIAN_FILTER_ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_filter_architectures(
        OperationId::MedianFilter,
        MODE,
        crate::compute::registry::support::StrategyGuard::FilterNativeByteRankWindow {
            channels: 4,
        },
    );
static RANK_FILTER_ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_filter_architectures(
        OperationId::RankFilter,
        MODE,
        crate::compute::registry::support::StrategyGuard::FilterNativeByteRankWindow {
            channels: 4,
        },
    );
static GAUSSIAN_BLUR_ARCHITECTURES: [ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_blur_architectures(
        OperationId::GaussianBlur,
        MODE,
        4,
    );
static BOX_BLUR_ARCHITECTURES: [ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_blur_architectures(
        OperationId::BoxBlur,
        MODE,
        4,
    );
static BOX_BLUR_XY_ARCHITECTURES: [ImplementationSupport; 5] =
    crate::compute::pool_cpu::ops::filter::helpers::native_byte_blur_architectures(
        OperationId::BoxBlurXY,
        MODE,
        4,
    );

crate::compute::pool_cpu::ops::filter::helpers::native_filter3x3_architectures!(MODE, 4);
crate::compute::pool_cpu::ops::filter::helpers::native_filter3x3_arch_leaf!(
    ImageRgbPremultiplied8,
    RgbaImage,
    4
);
crate::compute::pool_cpu::ops::filter::helpers::native_filter5x5_architectures!(MODE, 4);
crate::compute::pool_cpu::ops::filter::helpers::native_filter5x5_arch_leaf!(
    ImageRgbPremultiplied8,
    RgbaImage,
    4
);

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn support(operation: OperationId) -> ModeSupport {
    match operation {
        OperationId::Filter3x3 => {
            pillow_kernel(OperationId::Filter3x3, MODE, FILTER3X3_ARCHITECTURES)
        }
        OperationId::Filter5x5 => {
            pillow_kernel(OperationId::Filter5x5, MODE, FILTER5X5_ARCHITECTURES)
        }
        OperationId::GaussianBlur => ModeSupport::cpu(
            OperationId::GaussianBlur,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::GaussianBlur),
            &GAUSSIAN_BLUR_ARCHITECTURES,
        ),
        OperationId::BoxBlur => ModeSupport::cpu(
            OperationId::BoxBlur,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::BoxBlur),
            &BOX_BLUR_ARCHITECTURES,
        ),
        OperationId::BoxBlurXY => ModeSupport::cpu(
            OperationId::BoxBlurXY,
            MODE,
            OutputModeRule::Preserve,
            inputs_for(OperationId::BoxBlurXY),
            &BOX_BLUR_XY_ARCHITECTURES,
        ),
        // NO_PILLOW_SUPPORT: Pillow 12.2 rank filters require scalar storage;
        // this native mode strategy filters native channels.
        OperationId::MedianFilter => core_only(
            OperationId::MedianFilter,
            MODE,
            &MEDIAN_FILTER_ARCHITECTURES,
        ),
        // NO_PILLOW_SUPPORT: Pillow 12.2 rank filters require scalar storage;
        // this native mode strategy filters native channels.
        OperationId::MaxFilter => {
            core_only(OperationId::MaxFilter, MODE, &MAX_FILTER_ARCHITECTURES)
        }
        // NO_PILLOW_SUPPORT: Pillow 12.2 rank filters require scalar storage;
        // this native mode strategy filters native channels.
        OperationId::MinFilter => {
            core_only(OperationId::MinFilter, MODE, &MIN_FILTER_ARCHITECTURES)
        }
        // NO_PILLOW_SUPPORT: Pillow 12.2 rank filters require scalar storage;
        // this native mode strategy filters native channels.
        OperationId::RankFilter => {
            core_only(OperationId::RankFilter, MODE, &RANK_FILTER_ARCHITECTURES)
        }
        _ => ModeSupport::Rejected {
            mode: MODE,
            reason: "non-filter operation reached filter mode strategy",
            kind: crate::compute::registry::support::RejectionKind::InternalError,
        },
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn execute_architecture_blur(
    image: &DynamicImage,
    request: super::super::ops::FilterRequest,
    selection: &StrategySelection,
    context: &crate::compute::ExecutionContext,
) -> Result<DynamicImage, PilError> {
    crate::compute::pool_cpu::ops::filter::helpers::validate_native_byte_blur_selection(
        selection, MODE, 4, request, context,
    )?;
    crate::compute::pool_cpu::ops::filter::helpers::execute_native_byte_blur::<4>(
        image, MODE, request, selection, context,
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn execute(
    image: &DynamicImage,
    request: super::super::ops::FilterRequest,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    if selection.implementation.architecture != Architecture::Default
        && matches!(
            request,
            super::super::ops::FilterRequest::MaxFilter { .. }
                | super::super::ops::FilterRequest::MinFilter { .. }
        )
    {
        return crate::compute::pool_cpu::ops::filter::helpers::execute_native_byte_extrema(
            image, request, MODE, 4, selection,
        );
    }

    if selection.implementation.architecture != Architecture::Default
        && matches!(
            request,
            super::super::ops::FilterRequest::MedianFilter { .. }
                | super::super::ops::FilterRequest::RankFilter { .. }
        )
    {
        return crate::compute::pool_cpu::ops::filter::helpers::execute_native_byte_rank(
            image, request, MODE, 4, selection,
        );
    }

    if matches!(request, super::super::ops::FilterRequest::Filter5x5 { .. }) {
        if selection.implementation.architecture != Architecture::Default {
            if let Some(output) = execute_filter5x5_small_uniform(image, request)? {
                return Ok(output);
            }
        }
        return crate::compute::pool_cpu::ops::filter::helpers::native_filter5x5_arch_dispatch!(
            selection.implementation.architecture,
            image,
            request,
            super::default::execute,
            execute_filter5x5_vectorized
        );
    }
    if matches!(request, super::super::ops::FilterRequest::Filter3x3 { .. }) {
        return match selection.implementation.architecture {
            Architecture::Default => super::default::execute(image, request),
            Architecture::Sse2
            | Architecture::Avx
            | Architecture::AvxFma
            | Architecture::Avx2
            | Architecture::Avx2Fma
            | Architecture::Neon
            | Architecture::WasmSimd128 => execute_filter3x3_vectorized(image, request),
            _ => Err(PilError::InternalError(
                "filter selected an unowned Filter3x3 architecture".into(),
            )),
        };
    }
    if selection.implementation.architecture != Architecture::Default {
        return Err(PilError::InternalError(
            "filter selected an unowned architecture".into(),
        ));
    }
    super::default::execute(image, request)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn mode_filter_support()
-> crate::compute::registry::support::ModeSupport {
    super::super::ops::serial_mode_filter(MODE)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(in crate::compute::pool_cpu::ops::filter) fn execute_mode_filter(
    image: &crate::raster::DynamicImage,
    size: u32,
) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
    let DynamicImage::ImageRgbPremultiplied8(image) = image else {
        return Err(crate::error::PilError::InternalError(
            "ModeFilter mode strategy received a mismatched raster variant".into(),
        ));
    };
    super::default::execute_mode_filter(image, size)
}
