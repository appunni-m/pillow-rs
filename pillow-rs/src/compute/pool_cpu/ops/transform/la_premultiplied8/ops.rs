//! Exact ImageLaPremultiplied8 Transform support and Default strategy.

use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::ops::transform::helpers::{
    architecture_support,
    strategy::{self, Strategy},
};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

static ARCHITECTURES: [ImplementationSupport; 1] =
    [architecture_support::avx512f_affine_bilinear_architecture(
        Mode::ImageLaPremultiplied8,
        2,
    )];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Transform,
    Mode::ImageLaPremultiplied8,
    OutputModeRule::Preserve,
    super::super::ops::TRANSFORM_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    strategy::prepare(SUPPORT, image, request, context)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageLaPremultiplied8(source) = plan.implementation.image else {
        return Err(PilError::InternalError(
            "Transform ImageLaPremultiplied8 source identity mismatch".into(),
        ));
    };
    let request = plan.implementation.request;
    match plan.selection().implementation.architecture {
        crate::compute::Architecture::Default => {
            super::default::transform_impl::execute(source, request)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        crate::compute::Architecture::Avx512F => {
            super::avx512f::transform_impl::execute(source, request, plan.selection())
        }
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageLaPremultiplied8"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute_into(plan: Strategy<'_>, output: &mut DynamicImage) -> Result<(), PilError> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx512f_specific =
        Some(super::avx512f::transform_impl::execute_into as strategy::ExecuteAvx512FInto<_>);
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let avx512f_specific = None;
    strategy::typed_execute_into_avx512f!(
        ImageLaPremultiplied8,
        plan,
        output,
        super::default::transform_impl::execute_into,
        None,
        avx512f_specific,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    plan: Strategy<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx512f_specific = Some(
        super::avx512f::transform_impl::execute_into_with_validity
            as strategy::ExecuteAvx512FIntoWithValidity<_>,
    );
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let avx512f_specific = None;
    strategy::typed_execute_into_with_validity_avx512f!(
        ImageLaPremultiplied8,
        plan,
        output,
        validity,
        super::default::transform_impl::execute_into_with_validity,
        None,
        avx512f_specific,
    )
}
