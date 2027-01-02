//! Exact ImageI16 Transform support and typed affine strategy.
// Source no-go for AVX-512F (2026-12-13): all four byte-order identities share
// the typed nearest and byte-plane bilinear routes. Bilinear must serialize each
// row, filter its first `width` bytes, then restore the second fill byte; AVX-512F
// has no byte/word gather, and a direct kernel would retain the conversion while
// adding scalar gathers. No complete-call opportunity is justified by this path.

use crate::compute::pool_cpu::ops::transform::helpers::{
    architecture_support,
    strategy::{self, Strategy},
};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::compute::registry::support::{ModeSupport, OperationId, OutputModeRule};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

static ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 7] =
    architecture_support::i16_affine_architectures(Mode::ImageI16);

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Transform,
    Mode::ImageI16,
    OutputModeRule::Preserve,
    super::super::ops::TRANSFORM_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    strategy::prepare(SUPPORT, image, request, context)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageI16(source) = plan.implementation.image else {
        return Err(PilError::InternalError(
            "Transform I;16 source identity mismatch".into(),
        ));
    };
    let request = plan.implementation.request;
    match plan.selection().implementation.architecture {
        Architecture::Default => super::default::transform_impl::execute(source, request),
        Architecture::Avx2 | Architecture::Avx2Fma => {
            super::avx2::transform_impl::execute(source, request)
        }
        Architecture::Avx | Architecture::AvxFma => {
            super::avx::transform_impl::execute(source, request)
        }
        Architecture::Sse2 => super::sse2::transform_impl::execute(source, request),
        Architecture::Neon => super::neon::transform_impl::execute(source, request),
        Architecture::WasmSimd128 => super::wasm_simd128::transform_impl::execute(source, request),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageI16"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into(plan: Strategy<'_>, output: &mut DynamicImage) -> Result<(), PilError> {
    strategy::typed_execute_into!(
        ImageI16,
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
    )
}

// VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    plan: Strategy<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    strategy::typed_execute_into_with_validity!(
        ImageI16,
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
    )
}
