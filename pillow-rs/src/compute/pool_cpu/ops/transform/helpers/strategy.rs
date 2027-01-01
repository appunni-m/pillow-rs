//! Shared preparation for mode-owned Transform strategies.

use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::registry::support::{
    ModeSupport, PaletteKnowledge, StrategyInputs, StrategySelection, SupportAssessment,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::DynamicImage;

use super::super::ops::TransformRequest;

pub(crate) struct TransformPlan<'a> {
    pub(crate) image: &'a DynamicImage,
    pub(crate) request: TransformRequest<'a>,
}

pub(crate) type Strategy<'a> = Prepared<TransformPlan<'a>>;

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    support: ModeSupport,
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let selection = match support.assess(context, facts(image, request))? {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "Transform preparation requires materialized input facts".into(),
            ));
        }
    };
    Ok(Prepared::new(TransformPlan { image, request }, selection))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn facts(image: &DynamicImage, request: TransformRequest<'_>) -> StrategyInputs {
    StrategyInputs {
        width: image.width(),
        height: image.height(),
        byte_len: Some(image.as_bytes().len()),
        palette: PaletteKnowledge::Absent,
        request: request.facts(),
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn selection<'a>(plan: &'a Strategy<'_>) -> &'a StrategySelection {
    plan.selection()
}

pub(crate) type ExecuteInto<Image> =
    for<'a> fn(&Image, TransformRequest<'a>, &mut Image) -> Result<(), PilError>;
pub(crate) type ExecuteIntoWithValidity<Image> =
    for<'a> fn(&Image, TransformRequest<'a>, &mut Image, &mut [u8]) -> Result<(), PilError>;
pub(crate) type ExecuteAvx512FInto<Image> = for<'a> fn(
    &Image,
    TransformRequest<'a>,
    &mut Image,
    &StrategySelection,
) -> Result<(), PilError>;
pub(crate) type ExecuteAvx512FIntoWithValidity<Image> = for<'a> fn(
    &Image,
    TransformRequest<'a>,
    &mut Image,
    &mut [u8],
    &StrategySelection,
) -> Result<(), PilError>;

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_into<Image>(
    plan: &Strategy<'_>,
    input: &Image,
    output: &mut Image,
    default: ExecuteInto<Image>,
    architecture_specific: Option<ExecuteInto<Image>>,
) -> Result<(), PilError> {
    let architecture = plan.selection().implementation.architecture;
    let request = plan.implementation.request;
    match architecture {
        Architecture::Default => default(input, request, output),
        Architecture::Avx2
        | Architecture::Avx2Fma
        | Architecture::Avx
        | Architecture::AvxFma
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => architecture_specific.ok_or_else(|| {
            PilError::InternalError(format!(
                "Transform {architecture:?} has no direct destination strategy"
            ))
        })?(input, request, output),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_avx512f<Image>(
    plan: &Strategy<'_>,
    input: &Image,
    output: &mut Image,
    default: ExecuteInto<Image>,
    architecture_specific: Option<ExecuteInto<Image>>,
    avx512f_specific: Option<ExecuteAvx512FInto<Image>>,
) -> Result<(), PilError> {
    if plan.selection().implementation.architecture == Architecture::Avx512F {
        return avx512f_specific.ok_or_else(|| {
            PilError::InternalError("Transform AVX-512F has no direct destination strategy".into())
        })?(input, plan.implementation.request, output, plan.selection());
    }
    execute_into(plan, input, output, default, architecture_specific)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity<Image>(
    plan: &Strategy<'_>,
    input: &Image,
    output: &mut Image,
    validity: &mut [u8],
    default: ExecuteIntoWithValidity<Image>,
    architecture_specific: Option<ExecuteIntoWithValidity<Image>>,
) -> Result<(), PilError> {
    let architecture = plan.selection().implementation.architecture;
    let request = plan.implementation.request;
    match architecture {
        Architecture::Default => default(input, request, output, validity),
        Architecture::Avx2
        | Architecture::Avx2Fma
        | Architecture::Avx
        | Architecture::AvxFma
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => architecture_specific.ok_or_else(|| {
            PilError::InternalError(format!(
                "Transform {architecture:?} has no direct destination validity strategy"
            ))
        })?(input, request, output, validity),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Transform validity"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute_into_with_validity_avx512f<Image>(
    plan: &Strategy<'_>,
    input: &Image,
    output: &mut Image,
    validity: &mut [u8],
    default: ExecuteIntoWithValidity<Image>,
    architecture_specific: Option<ExecuteIntoWithValidity<Image>>,
    avx512f_specific: Option<ExecuteAvx512FIntoWithValidity<Image>>,
) -> Result<(), PilError> {
    if plan.selection().implementation.architecture == Architecture::Avx512F {
        return avx512f_specific.ok_or_else(|| {
            PilError::InternalError(
                "Transform AVX-512F has no direct destination validity strategy".into(),
            )
        })?(
            input,
            plan.implementation.request,
            output,
            validity,
            plan.selection(),
        );
    }
    execute_into_with_validity(
        plan,
        input,
        output,
        validity,
        default,
        architecture_specific,
    )
}

macro_rules! typed_execute_into {
    (
        $variant:ident,
        $plan:ident,
        $output:ident,
        $default:path,
        $architecture_specific:expr $(,)?
    ) => {{
        let (
            $crate::raster::DynamicImage::$variant(source),
            $crate::raster::DynamicImage::$variant(destination),
        ) = ($plan.implementation.image, &mut *$output)
        else {
            return Err($crate::error::PilError::InternalError(
                concat!(
                    "Transform exact ",
                    stringify!($variant),
                    " source/output mismatch"
                )
                .into(),
            ));
        };
        $crate::compute::pool_cpu::ops::transform::helpers::strategy::execute_into(
            &$plan,
            source,
            destination,
            $default,
            $architecture_specific,
        )
    }};
}

pub(crate) use typed_execute_into;

macro_rules! typed_execute_into_avx512f {
    (
        $variant:ident,
        $plan:ident,
        $output:ident,
        $default:path,
        $architecture_specific:expr,
        $avx512f_specific:expr $(,)?
    ) => {{
        let (
            $crate::raster::DynamicImage::$variant(source),
            $crate::raster::DynamicImage::$variant(destination),
        ) = ($plan.implementation.image, &mut *$output)
        else {
            return Err($crate::error::PilError::InternalError(
                concat!(
                    "Transform exact ",
                    stringify!($variant),
                    " source/output mismatch"
                )
                .into(),
            ));
        };
        $crate::compute::pool_cpu::ops::transform::helpers::strategy::execute_into_with_avx512f(
            &$plan,
            source,
            destination,
            $default,
            $architecture_specific,
            $avx512f_specific,
        )
    }};
}

pub(crate) use typed_execute_into_avx512f;

macro_rules! typed_execute_into_with_validity {
    (
        $variant:ident,
        $plan:ident,
        $output:ident,
        $validity:ident,
        $default:path,
        $architecture_specific:expr $(,)?
    ) => {{
        let (
            $crate::raster::DynamicImage::$variant(source),
            $crate::raster::DynamicImage::$variant(destination),
        ) = ($plan.implementation.image, &mut *$output)
        else {
            return Err($crate::error::PilError::InternalError(
                concat!(
                    "Transform exact ",
                    stringify!($variant),
                    " source/output mismatch"
                )
                .into(),
            ));
        };
        $crate::compute::pool_cpu::ops::transform::helpers::strategy::execute_into_with_validity(
            &$plan,
            source,
            destination,
            $validity,
            $default,
            $architecture_specific,
        )
    }};
}

pub(crate) use typed_execute_into_with_validity;

macro_rules! typed_execute_into_with_validity_avx512f {
    (
        $variant:ident,
        $plan:ident,
        $output:ident,
        $validity:ident,
        $default:path,
        $architecture_specific:expr,
        $avx512f_specific:expr $(,)?
    ) => {{
        let (
            $crate::raster::DynamicImage::$variant(source),
            $crate::raster::DynamicImage::$variant(destination),
        ) = ($plan.implementation.image, &mut *$output)
        else {
            return Err($crate::error::PilError::InternalError(
                concat!(
                    "Transform exact ",
                    stringify!($variant),
                    " source/output mismatch"
                )
                .into(),
            ));
        };
        $crate::compute::pool_cpu::ops::transform::helpers::strategy::execute_into_with_validity_avx512f(
            &$plan,
            source,
            destination,
            $validity,
            $default,
            $architecture_specific,
            $avx512f_specific,
        )
    }};
}

pub(crate) use typed_execute_into_with_validity_avx512f;
