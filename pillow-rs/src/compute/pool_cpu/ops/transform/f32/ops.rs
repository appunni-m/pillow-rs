//! Exact ImageF32 Transform support and mode strategy.
// AVX-512F MESH nearest/bilinear strategies use clipped record coordinates;
// invalid pixels clear only for implicit fill. Affine uses fused arithmetic,
// while Perspective, Quad, and MESH retain separate x86 multiply/add order.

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

static ARCHITECTURES: [ImplementationSupport; 13] = {
    let vector = architecture_support::architectures(Mode::ImageF32, 4);
    [
        vector[0],
        vector[1],
        vector[2],
        vector[3],
        vector[4],
        ImplementationSupport::cpu(
            OperationId::Transform,
            Mode::ImageF32,
            Architecture::Aarch64,
            cfg!(target_arch = "aarch64"),
            &[],
            StrategyGuard::Always,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            Mode::ImageF32,
            Architecture::X86,
            cfg!(target_arch = "x86"),
            &[],
            StrategyGuard::Always,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            Mode::ImageF32,
            Architecture::X86_64,
            cfg!(target_arch = "x86_64"),
            &[],
            StrategyGuard::Always,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            Mode::ImageF32,
            Architecture::Wasm32,
            cfg!(target_arch = "wasm32"),
            &[],
            StrategyGuard::Always,
        ),
        architecture_support::avx512f_f32_affine_bilinear_architecture(Mode::ImageF32),
        architecture_support::avx512f_f32_projective_bilinear_architecture(Mode::ImageF32),
        architecture_support::avx512f_f32_mesh_nearest_architecture(Mode::ImageF32),
        architecture_support::avx512f_f32_mesh_bilinear_architecture(Mode::ImageF32),
    ]
};

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Transform,
    Mode::ImageF32,
    OutputModeRule::Preserve,
    super::super::ops::TRANSFORM_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    strategy::prepare(SUPPORT, image, request, context)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let selection = *plan.selection();
    let DynamicImage::ImageF32(source) = plan.implementation.image else {
        return Err(PilError::InternalError(
            "Transform ImageF32 source identity mismatch".into(),
        ));
    };
    let request = plan.implementation.request;
    match selection.implementation.architecture {
        Architecture::Default => super::default::transform_impl::execute(source, request),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::execute(source, request),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::execute(source, request),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::execute(source, request),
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
            "unexpected {architecture:?} architecture selected for Transform ImageF32"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into(plan: Strategy<'_>, output: &mut DynamicImage) -> Result<(), PilError> {
    let selection = *plan.selection();
    let (DynamicImage::ImageF32(source), DynamicImage::ImageF32(destination)) =
        (plan.implementation.image, &mut *output)
    else {
        return Err(PilError::InternalError(
            "Transform F destination mode mismatch".into(),
        ));
    };
    let architecture = selection.implementation.architecture;
    let request = plan.implementation.request;
    match architecture {
        Architecture::Default => {
            super::default::transform_impl::execute_into(source, request, destination)
        }
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => {
            super::aarch64::transform_impl::execute_into(source, request, destination)
        }
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::execute_into(source, request, destination),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => {
            super::x86_64::transform_impl::execute_into(source, request, destination)
        }
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => {
            super::wasm32::transform_impl::execute_into(source, request, destination)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => {
            super::avx512f::transform_impl::execute_into(source, request, destination, &selection)
        }
        Architecture::Avx2
        | Architecture::Avx2Fma
        | Architecture::Avx
        | Architecture::AvxFma
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => strategy::execute_into(
            &plan,
            source,
            destination,
            super::default::transform_impl::execute_into,
            match plan.selection().implementation.architecture {
                Architecture::Neon => {
                    Some(super::neon::transform_impl::execute_into as strategy::ExecuteInto<_>)
                }
                Architecture::Sse2 => {
                    Some(super::sse2::transform_impl::execute_into as strategy::ExecuteInto<_>)
                }
                Architecture::Avx | Architecture::AvxFma => {
                    Some(super::avx::transform_impl::execute_into as strategy::ExecuteInto<_>)
                }
                Architecture::Avx2 | Architecture::Avx2Fma => {
                    Some(super::avx2::transform_impl::execute_into as strategy::ExecuteInto<_>)
                }
                Architecture::WasmSimd128 => Some(
                    super::wasm_simd128::transform_impl::execute_into as strategy::ExecuteInto<_>,
                ),
                _ => None,
            },
        ),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-projective-policy; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    plan: Strategy<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    let selection = *plan.selection();
    let (DynamicImage::ImageF32(source), DynamicImage::ImageF32(destination)) =
        (plan.implementation.image, &mut *output)
    else {
        return Err(PilError::InternalError(
            "Transform F destination mode mismatch".into(),
        ));
    };
    let architecture = selection.implementation.architecture;
    let request = plan.implementation.request;
    match architecture {
        Architecture::Default => super::default::transform_impl::execute_into_with_validity(
            source,
            request,
            destination,
            validity,
        ),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::execute_into_with_validity(
            source,
            request,
            destination,
            validity,
        ),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::execute_into_with_validity(
            source,
            request,
            destination,
            validity,
        ),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::execute_into_with_validity(
            source,
            request,
            destination,
            validity,
        ),
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::execute_into_with_validity(
            source,
            request,
            destination,
            validity,
        ),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => super::avx512f::transform_impl::execute_into_with_validity(
            source,
            request,
            destination,
            validity,
            &selection,
        ),
        Architecture::Avx2
        | Architecture::Avx2Fma
        | Architecture::Avx
        | Architecture::AvxFma
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => strategy::execute_into_with_validity(
            &plan,
            source,
            destination,
            validity,
            super::default::transform_impl::execute_into_with_validity,
            match plan.selection().implementation.architecture {
                Architecture::Neon => Some(
                    super::neon::transform_impl::execute_into_with_validity
                        as strategy::ExecuteIntoWithValidity<_>,
                ),
                Architecture::Sse2 => Some(
                    super::sse2::transform_impl::execute_into_with_validity
                        as strategy::ExecuteIntoWithValidity<_>,
                ),
                Architecture::Avx | Architecture::AvxFma => Some(
                    super::avx::transform_impl::execute_into_with_validity
                        as strategy::ExecuteIntoWithValidity<_>,
                ),
                Architecture::Avx2 | Architecture::Avx2Fma => Some(
                    super::avx2::transform_impl::execute_into_with_validity
                        as strategy::ExecuteIntoWithValidity<_>,
                ),
                Architecture::WasmSimd128 => Some(
                    super::wasm_simd128::transform_impl::execute_into_with_validity
                        as strategy::ExecuteIntoWithValidity<_>,
                ),
                _ => None,
            },
        ),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    architecture: Architecture,
    input: &crate::raster::RgbaImage,
    output: &mut crate::raster::RgbaImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    _selection: &StrategySelection,
) -> Result<(), PilError> {
    match architecture {
        Architecture::Default => super::default::transform_impl::apply_mesh_record(
            input,
            output,
            request,
            box_coordinates,
            coefficients,
        ),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::apply_mesh_record(
            input,
            output,
            request,
            box_coordinates,
            coefficients,
        ),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::apply_mesh_record(
            input,
            output,
            request,
            box_coordinates,
            coefficients,
        ),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::apply_mesh_record(
            input,
            output,
            request,
            box_coordinates,
            coefficients,
        ),
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::apply_mesh_record(
            input,
            output,
            request,
            box_coordinates,
            coefficients,
        ),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F => super::avx512f::transform_impl::apply_mesh_record(
            input,
            output,
            request,
            box_coordinates,
            coefficients,
            _selection,
        ),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32 MESH"
        ))),
    }
}
