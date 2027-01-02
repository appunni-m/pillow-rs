//! Exact ImageRgbPremultiplied8 Transform support and mode strategy.

use crate::compute::pool_cpu::ops::transform::helpers::{
    architecture_support,
    strategy::{self, Strategy},
};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::compute::registry::support::{ModeSupport, OperationId, OutputModeRule};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

static ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 6] =
    architecture_support::nearest_plus_avx512f_affine_bilinear_architectures(
        Mode::ImageRgbPremultiplied8,
        4,
    );

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Transform,
    Mode::ImageRgbPremultiplied8,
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
    let DynamicImage::ImageRgbPremultiplied8(source) = plan.implementation.image else {
        return Err(PilError::InternalError(
            "Transform ImageRgbPremultiplied8 source identity mismatch".into(),
        ));
    };
    let request = plan.implementation.request;
    match plan.selection().implementation.architecture {
        Architecture::Default => super::default::transform_impl::execute(source, request),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => {
            super::avx512f::transform_impl::execute(source, request, plan.selection())
        }
        Architecture::Avx2 => super::avx2::transform_impl::execute(source, request),
        Architecture::Avx => super::avx::transform_impl::execute(source, request),
        Architecture::Sse2 => super::sse2::transform_impl::execute(source, request),
        Architecture::Neon => super::neon::transform_impl::execute(source, request),
        Architecture::WasmSimd128 => super::wasm_simd128::transform_impl::execute(source, request),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageRgbPremultiplied8"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into(plan: Strategy<'_>, output: &mut DynamicImage) -> Result<(), PilError> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx512f_specific =
        Some(super::avx512f::transform_impl::execute_into as strategy::ExecuteAvx512FInto<_>);
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let avx512f_specific = None;
    strategy::typed_execute_into_avx512f!(
        ImageRgbPremultiplied8,
        plan,
        output,
        super::default::transform_impl::execute_into,
        match plan.selection().implementation.architecture {
            Architecture::Neon =>
                Some(super::neon::transform_impl::execute_into as strategy::ExecuteInto<_>),
            Architecture::Sse2 =>
                Some(super::sse2::transform_impl::execute_into as strategy::ExecuteInto<_>),
            Architecture::Avx | Architecture::AvxFma =>
                Some(super::avx::transform_impl::execute_into as strategy::ExecuteInto<_>),
            Architecture::Avx2 | Architecture::Avx2Fma =>
                Some(super::avx2::transform_impl::execute_into as strategy::ExecuteInto<_>),
            Architecture::WasmSimd128 =>
                Some(super::wasm_simd128::transform_impl::execute_into as strategy::ExecuteInto<_>),
            _ => None,
        },
        avx512f_specific,
    )
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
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
        ImageRgbPremultiplied8,
        plan,
        output,
        validity,
        super::default::transform_impl::execute_into_with_validity,
        match plan.selection().implementation.architecture {
            Architecture::Neon => Some(
                super::neon::transform_impl::execute_into_with_validity
                    as strategy::ExecuteIntoWithValidity<_>
            ),
            Architecture::Sse2 => Some(
                super::sse2::transform_impl::execute_into_with_validity
                    as strategy::ExecuteIntoWithValidity<_>
            ),
            Architecture::Avx | Architecture::AvxFma => Some(
                super::avx::transform_impl::execute_into_with_validity
                    as strategy::ExecuteIntoWithValidity<_>
            ),
            Architecture::Avx2 | Architecture::Avx2Fma => Some(
                super::avx2::transform_impl::execute_into_with_validity
                    as strategy::ExecuteIntoWithValidity<_>
            ),
            Architecture::WasmSimd128 => Some(
                super::wasm_simd128::transform_impl::execute_into_with_validity
                    as strategy::ExecuteIntoWithValidity<_>
            ),
            _ => None,
        },
        avx512f_specific,
    )
}
