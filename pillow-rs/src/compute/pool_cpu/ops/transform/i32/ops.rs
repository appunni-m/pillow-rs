//! Exact ImageI32 Transform support and mode strategy.
// AVX-512F affine and Projective/Quad nearest/bilinear use dword gathers for
// the exact four-byte I32 carrier. Affine nearest retains the shared fixed-
// point path when eligible and its fused generic fallback; filtered routes
// preserve x86 multiply/add order and wrapping i32 sample differences.
// AVX-512F Mesh nearest/bilinear also uses dword gathers, with support guarded
// by the clipped per-record width and the same invalid-pixel fill contract.

use crate::compute::pool_cpu::ops::transform::helpers::{
    architecture_support,
    strategy::{self, Strategy},
};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
    StrategySelection,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

// TODO(pillow-rs#3ptb): verify public I32 Transform output/fault parity,
// selected and fallback receipts, native x86 execution, and complete-call
// latency for these six AVX-512F method/filter routes before retaining them.
static ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 15] = {
    let standard = architecture_support::architectures(Mode::ImageI32, 4);
    [
        standard[0],
        standard[1],
        standard[2],
        standard[3],
        standard[4],
        baseline(Architecture::Aarch64, cfg!(target_arch = "aarch64")),
        baseline(Architecture::X86, cfg!(target_arch = "x86")),
        baseline(Architecture::X86_64, cfg!(target_arch = "x86_64")),
        baseline(Architecture::Wasm32, cfg!(target_arch = "wasm32")),
        architecture_support::avx512f_i32_affine_nearest_architecture(Mode::ImageI32),
        architecture_support::avx512f_i32_affine_bilinear_architecture(Mode::ImageI32),
        architecture_support::avx512f_i32_projective_nearest_architecture(Mode::ImageI32),
        architecture_support::avx512f_i32_projective_bilinear_architecture(Mode::ImageI32),
        architecture_support::avx512f_i32_mesh_nearest_architecture(Mode::ImageI32),
        architecture_support::avx512f_i32_mesh_bilinear_architecture(Mode::ImageI32),
    ]
};

// VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
const fn baseline(architecture: Architecture, compiled: bool) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        Mode::ImageI32,
        architecture,
        compiled,
        &[],
        StrategyGuard::Always,
    )
}

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Transform,
    Mode::ImageI32,
    OutputModeRule::Preserve,
    super::super::ops::TRANSFORM_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    strategy::prepare(SUPPORT, image, request, context)
}

// VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let selection = *plan.selection();
    let DynamicImage::ImageI32(source) = plan.implementation.image else {
        return Err(PilError::InternalError(
            "Transform ImageI32 source identity mismatch".into(),
        ));
    };
    let request = plan.implementation.request;
    match selection.implementation.architecture {
        Architecture::Default => super::default::transform_impl::execute(source, request),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::execute(source, request),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::execute(source, request),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::execute(source, request),
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::execute(source, request),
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
            "unexpected {architecture:?} architecture selected for Transform ImageI32"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into(plan: Strategy<'_>, output: &mut DynamicImage) -> Result<(), PilError> {
    {
        let architecture = plan.selection().implementation.architecture;
        let (DynamicImage::ImageI32(source), DynamicImage::ImageI32(destination)) =
            (plan.implementation.image, &mut *output)
        else {
            return Err(PilError::InternalError(
                "Transform I32 destination mode mismatch".into(),
            ));
        };
        let request = plan.implementation.request;
        match architecture {
            #[cfg(target_arch = "aarch64")]
            Architecture::Aarch64 => {
                return super::aarch64::transform_impl::execute_into(source, request, destination);
            }
            #[cfg(target_arch = "x86")]
            Architecture::X86 => {
                return super::x86::transform_impl::execute_into(source, request, destination);
            }
            #[cfg(target_arch = "x86_64")]
            Architecture::X86_64 => {
                return super::x86_64::transform_impl::execute_into(source, request, destination);
            }
            #[cfg(target_arch = "wasm32")]
            Architecture::Wasm32 => {
                return super::wasm32::transform_impl::execute_into(source, request, destination);
            }
            _ => (),
        }
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if plan.selection().implementation.architecture == Architecture::Avx512F {
        let selection = *plan.selection();
        let (DynamicImage::ImageI32(source), DynamicImage::ImageI32(destination)) =
            (plan.implementation.image, &mut *output)
        else {
            return Err(PilError::InternalError(
                "Transform ImageI32 source/output mismatch".into(),
            ));
        };
        return super::avx512f::transform_impl::execute_into(
            source,
            plan.implementation.request,
            destination,
            &selection,
        );
    }
    strategy::typed_execute_into!(
        ImageI32,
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

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    plan: Strategy<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    {
        let architecture = plan.selection().implementation.architecture;
        let (DynamicImage::ImageI32(source), DynamicImage::ImageI32(destination)) =
            (plan.implementation.image, &mut *output)
        else {
            return Err(PilError::InternalError(
                "Transform I32 destination mode mismatch".into(),
            ));
        };
        let request = plan.implementation.request;
        match architecture {
            #[cfg(target_arch = "aarch64")]
            Architecture::Aarch64 => {
                return super::aarch64::transform_impl::execute_into_with_validity(
                    source,
                    request,
                    destination,
                    validity,
                );
            }
            #[cfg(target_arch = "x86")]
            Architecture::X86 => {
                return super::x86::transform_impl::execute_into_with_validity(
                    source,
                    request,
                    destination,
                    validity,
                );
            }
            #[cfg(target_arch = "x86_64")]
            Architecture::X86_64 => {
                return super::x86_64::transform_impl::execute_into_with_validity(
                    source,
                    request,
                    destination,
                    validity,
                );
            }
            #[cfg(target_arch = "wasm32")]
            Architecture::Wasm32 => {
                return super::wasm32::transform_impl::execute_into_with_validity(
                    source,
                    request,
                    destination,
                    validity,
                );
            }
            _ => (),
        }
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if plan.selection().implementation.architecture == Architecture::Avx512F {
        let selection = *plan.selection();
        let (DynamicImage::ImageI32(source), DynamicImage::ImageI32(destination)) =
            (plan.implementation.image, &mut *output)
        else {
            return Err(PilError::InternalError(
                "Transform ImageI32 source/output mismatch".into(),
            ));
        };
        return super::avx512f::transform_impl::execute_into_with_validity(
            source,
            plan.implementation.request,
            destination,
            validity,
            &selection,
        );
    }
    strategy::typed_execute_into_with_validity!(
        ImageI32,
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

// VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    architecture: Architecture,
    source: &crate::raster::RgbaImage,
    output: &mut crate::raster::RgbaImage,
    request: TransformRequest<'_>,
    bbox: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    _selection: &StrategySelection,
) -> Result<(), PilError> {
    match architecture {
        Architecture::Default => super::default::transform_impl::apply_mesh_record(
            source,
            output,
            request,
            bbox,
            coefficients,
        ),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::apply_mesh_record(
            source,
            output,
            request,
            bbox,
            coefficients,
        ),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::apply_mesh_record(
            source,
            output,
            request,
            bbox,
            coefficients,
        ),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::apply_mesh_record(
            source,
            output,
            request,
            bbox,
            coefficients,
        ),
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::apply_mesh_record(
            source,
            output,
            request,
            bbox,
            coefficients,
        ),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => super::avx512f::transform_impl::apply_mesh_record(
            source,
            request,
            output,
            bbox,
            coefficients,
            _selection,
        ),
        unexpected => Err(PilError::InternalError(format!(
            "unexpected {unexpected:?} architecture selected for Transform I32 MESH"
        ))),
    }
}
