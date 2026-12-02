//! Exact ImageF32 Transform support and mode strategy.

use crate::compute::pool_cpu::ops::transform::helpers::{
    architecture_support,
    strategy::{self, Strategy},
};
use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

static ARCHITECTURES: [ImplementationSupport; 9] = {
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
    ]
};

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Transform,
    Mode::ImageF32,
    OutputModeRule::Preserve,
    super::super::ops::TRANSFORM_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    strategy::prepare(SUPPORT, image, request, context)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute(plan: Strategy<'_>) -> Result<DynamicImage, PilError> {
    match plan.selection().implementation.architecture {
        Architecture::Default => super::default::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        Architecture::Avx2 => super::avx2::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        Architecture::Avx => super::avx::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        Architecture::Sse2 => super::sse2::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        Architecture::Neon => super::neon::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        Architecture::WasmSimd128 => super::wasm_simd128::transform_impl::execute(
            plan.implementation.image,
            plan.implementation.request,
        ),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_into(plan: Strategy<'_>, output: &mut DynamicImage) -> Result<(), PilError> {
    let architecture = plan.selection().implementation.architecture;
    let input = plan.implementation.image;
    let request = plan.implementation.request;
    match architecture {
        Architecture::Default => {
            super::default::transform_impl::execute_into(input, request, output)
        }
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => {
            super::aarch64::transform_impl::execute_into(input, request, output)
        }
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::execute_into(input, request, output),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => super::x86::transform_impl::execute_into(input, request, output),
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::execute_into(input, request, output),
        Architecture::Avx2
        | Architecture::Avx2Fma
        | Architecture::Avx
        | Architecture::AvxFma
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => strategy::execute_into(
            plan,
            output,
            super::default::transform_impl::execute_into,
            Some(super::helpers::transform_impl::execute_into),
        ),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity(
    plan: Strategy<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    let architecture = plan.selection().implementation.architecture;
    let input = plan.implementation.image;
    let request = plan.implementation.request;
    match architecture {
        Architecture::Default => super::default::transform_impl::execute_into_with_validity(
            input, request, output, validity,
        ),
        #[cfg(target_arch = "aarch64")]
        Architecture::Aarch64 => super::aarch64::transform_impl::execute_into_with_validity(
            input, request, output, validity,
        ),
        #[cfg(target_arch = "x86_64")]
        Architecture::X86_64 => super::x86_64::transform_impl::execute_into_with_validity(
            input, request, output, validity,
        ),
        #[cfg(target_arch = "x86")]
        Architecture::X86 => {
            super::x86::transform_impl::execute_into_with_validity(input, request, output, validity)
        }
        #[cfg(target_arch = "wasm32")]
        Architecture::Wasm32 => super::wasm32::transform_impl::execute_into_with_validity(
            input, request, output, validity,
        ),
        Architecture::Avx2
        | Architecture::Avx2Fma
        | Architecture::Avx
        | Architecture::AvxFma
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => strategy::execute_into_with_validity(
            plan,
            output,
            validity,
            super::default::transform_impl::execute_into_with_validity,
            Some(super::helpers::transform_impl::execute_into_with_validity),
        ),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn apply_mesh_record(
    architecture: Architecture,
    input: &DynamicImage,
    output: &mut DynamicImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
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
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform ImageF32 MESH"
        ))),
    }
}
