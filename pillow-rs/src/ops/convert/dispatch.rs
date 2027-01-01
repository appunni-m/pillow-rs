use crate::compute::CpuExecutionRoute;
use crate::compute::registry::support::{
    OperationTargetComposition, OperationTargetCompositionKind, OutputModeRule,
};
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::Mode;

// VERIFY: source=reviewed@2027-01-02; parity=pass@2027-01-02/native-scalar-rgbx; benchmark=pending
pub(super) fn try_convert_scalar_to_rgbx(
    image: &Image,
    source_mode: Mode,
    context_override: Option<crate::compute::ExecutionContext>,
    route_override: Option<CpuExecutionRoute>,
) -> Result<Option<Image>, PilError> {
    if !matches!(source_mode, Mode::ImageI32 | Mode::ImageF32) {
        return Ok(None);
    }
    if crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT
        .scope_for_target(source_mode, Mode::ImageRgbx8)
        .is_none()
    {
        return Ok(None);
    }
    // The focused scalar RGBX probe checks output identity, clamp boundaries,
    // and the selected CPU strategy, including same-mode fallbacks.
    let (requested_backend, routed_context) = match route_override {
        Some(route) => (route.requested_backend(), route.context()),
        None => image.cpu_arch_execution_route()?,
    };
    let context = context_override.unwrap_or(routed_context);
    if requested_backend == Some(crate::compute::Backend::Gpu) {
        // TODO(pillow-rs#3ptb): route GPU-selected I/F→RGBX through a native
        // GPU strategy when the GPU Convert family is migrated.
        return Ok(None);
    }

    let (source, mut operation_receipts) = image.materialized_shared_for_ops_with_receipts()?;
    let operation = PipelineOp::Convert {
        mode: Mode::ImageRgbx8,
        matrix: None,
        dither: None,
    };
    let input = crate::compute::registry::support::OperationInputs {
        image: source.as_ref(),
        palette: crate::compute::registry::support::PaletteInput {
            rgb: None,
            alpha: &[],
            data: None,
        },
    };
    let raster = crate::compute::execute_eager_cpu_arch_image_operation_with_context_and_receipts(
        "Convert",
        source.as_ref(),
        context,
        requested_backend,
        None,
        &mut operation_receipts,
        |context| {
            let prepared = crate::compute::registry::prepare_cpu(&operation, input, context)?;
            let selection = *prepared.selection();
            Ok((prepared.execute()?, selection))
        },
    )?;
    image
        .from_mode_changed_dynamic_with_mode(raster, Mode::ImageRgbx8)
        .map(Some)
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(super) fn try_convert_early_modes(
    image: &Image,
    source_mode: Mode,
    target_mode: Mode,
    dither: Option<&str>,
    context: Option<crate::compute::ExecutionContext>,
    route: Option<CpuExecutionRoute>,
) -> Result<Option<Image>, PilError> {
    if source_mode == Mode::ImageRgb8
        && matches!(
            target_mode,
            Mode::ImageLaPremultiplied8 | Mode::ImageRgbx8 | Mode::ImageRgbPremultiplied8
        )
    {
        // An opaque RGB source needs no alpha arithmetic for these three
        // destinations. Reuse the native LA/RGBA converters and carry the
        // Pillow mode tag on the lazy result so SIMD and GPU can execute the
        // pixel work instead of materializing through the eager mode adapter.
        let result = Image::push_op(
            image,
            PipelineOp::Convert {
                mode: target_mode,
                matrix: None,
                dither: None,
            },
        );
        return Ok(Some(with_execution_context(result, context)));
    }
    if source_mode == Mode::ImageCmyk8 && target_mode == Mode::ImageRgb8 {
        let result = Image::push_op(
            image,
            PipelineOp::Convert {
                mode: Mode::ImageRgb8,
                matrix: None,
                dither: None,
            },
        );
        return Ok(Some(with_execution_context(result, context)));
    }
    if source_mode == target_mode {
        // The copied graph can still contain pending child work; keep the
        // caller's route attached even though this Convert is an identity.
        return Ok(Some(with_execution_context(image.copy(), context)));
    }
    let native_alpha_target = match (source_mode, target_mode) {
        (Mode::ImageLumaA8, Mode::ImageLaPremultiplied8)
        | (Mode::ImageRgbPremultiplied8, Mode::ImageLaPremultiplied8) => {
            Some(Mode::ImageLaPremultiplied8)
        }
        (Mode::ImageLaPremultiplied8, Mode::ImageLumaA8) => Some(Mode::ImageLumaA8),
        (Mode::ImageRgba8, Mode::ImageRgbPremultiplied8) => Some(Mode::ImageRgbPremultiplied8),
        (Mode::ImageRgbPremultiplied8, Mode::ImageRgba8) => Some(Mode::ImageRgba8),
        (Mode::ImageRgbPremultiplied8, Mode::ImageRgb8) => Some(Mode::ImageRgb8),
        (Mode::ImageRgbPremultiplied8, Mode::ImageRgbx8)
        | (Mode::ImageRgba8, Mode::ImageRgbx8)
        | (Mode::ImageLumaA8, Mode::ImageRgbx8) => Some(Mode::ImageRgbx8),
        _ => None,
    };
    if let Some(mode) = native_alpha_target {
        let result = Image::push_op(
            image,
            PipelineOp::Convert {
                mode,
                matrix: None,
                dither: None,
            },
        );
        return Ok(Some(with_execution_context(result, context)));
    }
    if let Some(composition) = crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT
        .target_composition_for(source_mode, target_mode)
    {
        return execute_target_composition(image, dither, composition, context, route).map(Some);
    }
    Ok(None)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(super) fn execute_target_composition(
    image: &Image,
    dither: Option<&str>,
    composition: OperationTargetComposition,
    context: Option<crate::compute::ExecutionContext>,
    route: Option<CpuExecutionRoute>,
) -> Result<Image, PilError> {
    if let crate::compute::registry::support::OperationRouteOutcome::Rejects {
        reason, kind, ..
    } = composition.outcome
    {
        return Err(kind.into_error(reason));
    }
    if composition.output != OutputModeRule::ByTargetMode {
        return Err(PilError::InternalError(
            "Convert wrapper composition omitted its declared target output".into(),
        ));
    }
    match composition.kind {
        OperationTargetCompositionKind::ConvertPremultiplied => Err(PilError::InternalError(
            "Convert premultiplied rejection route unexpectedly admitted execution".into(),
        )),
        OperationTargetCompositionKind::ConvertPalette => super::palette::convert_prepared_palette(
            image,
            composition.source_mode,
            composition.target_mode,
            dither,
            context,
            route,
        ),
        OperationTargetCompositionKind::ConvertLab => {
            super::operation::execute_convert_lab_composition(image, composition, context, route)
        }
        // This branch needs Convert's typed palette size and is executed by
        // `ConvertInputPlan::AdaptiveQuantize`, where the child is Quantize.
        OperationTargetCompositionKind::ConvertAdaptiveQuantize => Err(PilError::InternalError(
            "adaptive Convert quantization requires its typed palette-size route".into(),
        )),
        OperationTargetCompositionKind::ConvertGuard => Err(PilError::InternalError(
            "Convert guard route unexpectedly declared a successful composition".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
fn with_execution_context(
    image: Image,
    context: Option<crate::compute::ExecutionContext>,
) -> Image {
    match context {
        Some(context) => image.with_execution_context(context),
        None => image,
    }
}
