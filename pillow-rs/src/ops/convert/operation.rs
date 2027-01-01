use crate::compute::CpuExecutionRoute;
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

use super::input::{
    ConvertInputOutput, ConvertTransparencyPreflight, DitherInput, normalize_convert_dither,
    parse_dither,
};
use super::mode::{is_convert_target_mode, is_luma16_mode, is_nonstandard_mode};

impl Image {
    // VERIFY: source=reviewed@2027-01-01/rgba-pa; parity=pending; benchmark=pending
    pub(super) fn execute_rgba_palette_alpha_output(
        &self,
        colors: Option<i64>,
        context: Option<crate::compute::ExecutionContext>,
        requested_backend: Option<crate::compute::Backend>,
        pinned_backend: Option<crate::compute::Backend>,
    ) -> Result<ConvertInputOutput, PilError> {
        Ok(ConvertInputOutput {
            image: self.execute_rgba_palette_alpha(
                colors,
                context,
                requested_backend,
                pinned_backend,
            )?,
            transparency_info: super::input::ConvertTransparencyInfoDelta::Preserve,
            copy_source_info: true,
            warning: None,
        })
    }

    // Pillow quantizes the RGB bands of RGBA independently of alpha for PA.
    // Keep the child operations on the caller's selected backend and architecture.
    // VERIFY: source=reviewed@2027-01-01/rgba-pa; parity=pending; benchmark=pending
    pub(super) fn execute_rgba_palette_alpha(
        &self,
        colors: Option<i64>,
        context: Option<crate::compute::ExecutionContext>,
        requested_backend: Option<crate::compute::Backend>,
        pinned_backend: Option<crate::compute::Backend>,
    ) -> Result<Image, PilError> {
        self.validate_rgba_palette_alpha_composition()?;
        let colors = i32::try_from(colors.unwrap_or(256)).map_err(|_| {
            PilError::OverflowError("Python int too large to convert to C int".into())
        })?;
        let (requested, context) = match context {
            Some(context) => (requested_backend, context),
            None => self.cpu_arch_execution_route()?,
        };
        let route = CpuExecutionRoute::new(requested, context).with_pinned_backend(pinned_backend);
        let source = self
            .clone()
            .with_backend_and_execution_context(Some(route.child_backend()), context);
        let alpha = source.getchannel(3)?;
        let rgb = source.convert_with_execution_route(Mode::ImageRgb8, None, None, route)?;
        let palette = rgb.quantize_with_visible_mode_and_route(
            Some(colors),
            None,
            None,
            crate::ops::quantize::QuantizePalette::None,
            None,
            None,
            route,
        )?;
        let palette_bytes = palette.try_palette()?.unwrap_or_default();
        let palette_data = palette
            .palette_data()
            .map(crate::image::try_clone_palette_data)
            .transpose()?;
        let mut output =
            crate::ops::module_fns::merge(Mode::ImagePaletteAlpha8, &[palette, alpha])?
                .with_backend_and_execution_context(Some(route.child_backend()), context);
        output.set_pipeline_output_palette(Some(palette_bytes), None, palette_data);
        Ok(output)
    }

    // VERIFY: source=reviewed@2027-01-02/rgba-pa-alpha-transition; parity=pending; benchmark=pending
    fn validate_rgba_palette_alpha_composition(&self) -> Result<(), PilError> {
        use crate::compute::registry::support::{
            OperationId, OperationModeTransition, OperationRouteOutcome,
            OperationTargetCompositionKind, OperationTransitionSource, RequestFacts,
        };

        let source = self.mode_identity()?;
        let target = Mode::ImagePaletteAlpha8;
        let request = RequestFacts::ConvertTarget {
            target_mode: target,
            no_dither: false,
            adaptive_palette: false,
        };
        let composition = crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT
            .target_composition_for_request(source, target, request);
        let valid = composition.is_some_and(|composition| {
            composition.kind == OperationTargetCompositionKind::ConvertPalette
                && matches!(composition.outcome, OperationRouteOutcome::Produces)
                && matches!(
                    composition.transitions,
                    [
                        OperationModeTransition {
                            operation: OperationId::GetChannel,
                            source: OperationTransitionSource::Input,
                            target: Mode::ImageLuma8
                        },
                        OperationModeTransition {
                            operation: OperationId::Convert,
                            source: OperationTransitionSource::Input,
                            target: Mode::ImageRgb8
                        },
                        OperationModeTransition {
                            operation: OperationId::Quantize,
                            source: OperationTransitionSource::Previous,
                            target: Mode::ImagePalette8
                        },
                        OperationModeTransition {
                            operation: OperationId::Merge,
                            source: OperationTransitionSource::Previous,
                            target: Mode::ImagePaletteAlpha8
                        },
                    ]
                )
        });
        if !valid {
            return Err(PilError::InternalError(
                "Convert RGBA-to-PA composition does not match its child strategies".into(),
            ));
        }
        Ok(())
    }

    /// Converts this image to another Pillow mode.
    ///
    /// # Inputs
    ///
    /// - `mode`: exact destination raster mode.
    /// - `matrix`: optional Pillow conversion matrix for immediate conversion.
    ///   L consumes the first four coefficients from either accepted length;
    ///   RGB consumes all twelve coefficients from a 3x4 matrix. The 4-value
    ///   RGB and 12-value LAB routes are documented Rust-only extensions.
    /// - `dither`: optional dither name for binary and palette-like conversion.
    ///
    /// # Returns
    ///
    /// A new [`Image`] tagged with the destination mode. Matrix conversions
    /// execute immediately; mode-only conversions may be represented lazily in
    /// the pipeline.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when the mode, matrix, dither option, or source
    /// image data is invalid.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub fn convert(
        &self,
        mode: Mode,
        matrix: Option<Vec<f64>>,
        dither: Option<&str>,
        _palette: Option<&str>,
        _colors: Option<u32>,
    ) -> Result<Image, PilError> {
        self.convert_inner(mode, matrix, dither, None, None)
    }

    /// Converts using a CPU context injected by a composed caller.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn convert_with_execution_context(
        &self,
        mode: Mode,
        matrix: Option<Vec<f64>>,
        dither: Option<&str>,
        context: crate::compute::ExecutionContext,
    ) -> Result<Image, PilError> {
        self.convert_inner(mode, matrix, dither, Some(context), None)
    }

    /// Converts using the requested backend and architecture selected by a composed caller.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn convert_with_execution_route(
        &self,
        mode: Mode,
        matrix: Option<Vec<f64>>,
        dither: Option<&str>,
        route: CpuExecutionRoute,
    ) -> Result<Image, PilError> {
        self.convert_inner(mode, matrix, dither, None, Some(route))
    }

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    fn convert_inner(
        &self,
        mode: Mode,
        matrix: Option<Vec<f64>>,
        dither: Option<&str>,
        context: Option<crate::compute::ExecutionContext>,
        route: Option<CpuExecutionRoute>,
    ) -> Result<Image, PilError> {
        let src_mode = self.mode_identity()?;
        validate_convert_request(src_mode, mode, matrix.is_some())?;
        let context = route.map(CpuExecutionRoute::context).or(context);
        if matches!(src_mode, Mode::ImageI32 | Mode::ImageF32)
            && mode == Mode::ImageRgbx8
            && let Some(converted) =
                super::dispatch::try_convert_scalar_to_rgbx(self, src_mode, context, route)?
        {
            return Ok(converted);
        }
        if let Some(converted) =
            try_convert_prestandard(self, src_mode, mode, &matrix, dither, context, route)?
        {
            return Ok(with_convert_route(converted, context, route));
        }

        if mode == Mode::One {
            let dither_enum = parse_dither(dither)?;
            return super::binary::convert_to_binary(self, dither_enum, context, route);
        }

        if !(src_mode == Mode::ImageRgb8 && mode == Mode::ImageLuma8)
            && crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT
                .scope_for_target(src_mode, mode)
                .is_some()
        {
            if prepared_convert_validates_dither(src_mode, mode) {
                let _ = parse_dither(dither)?;
            }
            return Ok(with_convert_route(
                push_pipeline_convert(self, mode),
                context,
                route,
            ));
        }

        let _ = parse_dither(dither)?;

        if src_mode == Mode::ImageRgb8 && mode == Mode::ImageLuma8 {
            // RGB→L and ImageOps.grayscale share Pillow's exact fixed-point
            // luma contract. Reuse its native-layout executor so SIMD can
            // use the packed RGB kernel and GPU can upload RGB/read back L
            // without passing the conversion through an RGBA carrier.
            return Ok(with_convert_route(
                Image::push_op(self, PipelineOp::Grayscale),
                context,
                route,
            ));
        }
        Ok(with_convert_route(
            push_pipeline_convert(self, mode),
            context,
            route,
        ))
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

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
fn with_convert_route(
    image: Image,
    context: Option<crate::compute::ExecutionContext>,
    route: Option<CpuExecutionRoute>,
) -> Image {
    match route {
        Some(route) => {
            image.with_backend_and_execution_context(Some(route.child_backend()), route.context())
        }
        None => with_execution_context(image, context),
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
fn push_pipeline_convert(image: &Image, mode: Mode) -> Image {
    Image::push_op(
        image,
        PipelineOp::Convert {
            mode,
            matrix: None,
            dither: None,
        },
    )
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(super) fn prepared_convert_validates_dither(source: Mode, target: Mode) -> bool {
    // The prior One→L route widened to L, whose same-mode conversion returned
    // before parsing dither. Preserve that validation behavior on the direct
    // One strategy.
    if source == Mode::One && target == Mode::ImageLuma8 {
        return false;
    }
    // The previous I;16→I/F routes queued numeric conversion directly and did
    // not parse a dither value; native u16 strategies keep that contract.
    if is_luma16_mode(source) && matches!(target, Mode::ImageI32 | Mode::ImageF32) {
        return false;
    }
    if matches!(source, Mode::ImageI32 | Mode::ImageF32) {
        return matches!(
            target,
            Mode::ImageLumaA8
                | Mode::ImageRgba8
                | Mode::ImageCmyk8
                | Mode::ImageYCbCr8
                | Mode::ImageHsv8
        );
    }
    if is_nonstandard_mode(source) {
        return target != source
            && !(source == Mode::ImageCmyk8 && matches!(target, Mode::ImageI32 | Mode::ImageF32))
            && matches!(
                target,
                Mode::ImageHsv8
                    | Mode::ImageYCbCr8
                    | Mode::ImagePalette8
                    | Mode::ImageI32
                    | Mode::ImageF32
            );
    }
    true
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
fn validate_convert_request(
    source_mode: Mode,
    target_mode: Mode,
    has_matrix: bool,
) -> Result<(), PilError> {
    // Internal high-depth rasters have no Pillow conversion target spelling,
    // but exact same-mode Rust conversion is a typed identity copy.
    if !has_matrix && source_mode == target_mode {
        return Ok(());
    }
    if !has_matrix
        && source_mode == Mode::ImageLaPremultiplied8
        && let Some(composition) = crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT
            .target_composition_for(source_mode, target_mode)
        && composition.kind
            == crate::compute::registry::support::OperationTargetCompositionKind::ConvertGuard
        && let crate::compute::registry::support::OperationRouteOutcome::Rejects {
            reason,
            kind,
            ..
        } = composition.outcome
    {
        return Err(kind.into_error(reason));
    }
    // Check the target before source-specific dispatch; PA is handled by its
    // dedicated path below rather than by ColorMode.
    if !is_convert_target_mode(target_mode) {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    Ok(())
}

/// Validates ImagingCore's existing-destination Convert route without reading
/// or transforming pixel data.
// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn validate_imaging_core_convert_into(
    source_mode: Mode,
    target_mode: Mode,
) -> Result<(), PilError> {
    validate_convert_request(source_mode, target_mode, false)?;
    if source_mode == target_mode {
        return Ok(());
    }

    let support = &crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT;
    if let Some(composition) = support.target_composition_for(source_mode, target_mode) {
        if let crate::compute::registry::support::OperationRouteOutcome::Rejects {
            reason,
            kind,
            ..
        } = composition.outcome
        {
            return Err(kind.into_error(reason));
        }
        return Ok(());
    }
    if support.scope_for_target(source_mode, target_mode).is_some() {
        return Ok(());
    }

    let input = crate::compute::registry::support::StrategyInputs {
        width: 0,
        height: 0,
        byte_len: None,
        palette: crate::compute::registry::support::PaletteKnowledge::Unknown,
        request: crate::compute::registry::support::RequestFacts::Unspecified,
    }
    .with_convert_target(target_mode);
    let _ = support.for_mode(source_mode).assess_inputs(input)?;

    let source_name = source_mode.pillow_name().unwrap_or("unknown");
    let target_name = target_mode.pillow_name().unwrap_or("unknown");
    Err(PilError::ValueError(format!(
        "conversion from {source_name} to {target_name} not supported"
    )))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn try_convert_prestandard(
    image: &Image,
    source_mode: Mode,
    target_mode: Mode,
    matrix: &Option<Vec<f64>>,
    dither: Option<&str>,
    context: Option<crate::compute::ExecutionContext>,
    route: Option<CpuExecutionRoute>,
) -> Result<Option<Image>, PilError> {
    // Pillow applies the matrix before its same-mode fast path.
    if let Some(matrix) = matrix {
        return execute_matrix_conversion(image, target_mode, matrix, context, route).map(Some);
    }
    if let Some(converted) = super::dispatch::try_convert_early_modes(
        image,
        source_mode,
        target_mode,
        dither,
        context,
        route,
    )? {
        return Ok(Some(converted));
    }
    if target_mode == Mode::ImageLab8 {
        let support = &crate::compute::pool_cpu::ops::color::ops::CONVERT_SUPPORT;
        let Some(composition) = support.target_composition_for(source_mode, target_mode) else {
            if support.scope_for_target(source_mode, target_mode).is_some() {
                return Err(PilError::InternalError(
                    "LAB conversion support omitted its declared wrapper composition".into(),
                ));
            }
            return Ok(None);
        };
        return super::dispatch::execute_target_composition(
            image,
            dither,
            composition,
            context,
            route,
        )
        .map(Some);
    }
    // Preserve the existing eager wrapper for native I;16 destinations.
    // Other declared targets continue to the single prepared Convert
    // operation, where the exact source-mode strategy writes the final mode.
    super::luma16::try_convert_to_luma16(image, source_mode, target_mode, context, route)
}

/// Executes the LAB path declared by Convert's exact source/target contract.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(super) fn execute_convert_lab_composition(
    image: &Image,
    composition: crate::compute::registry::support::OperationTargetComposition,
    context: Option<crate::compute::ExecutionContext>,
    route: Option<CpuExecutionRoute>,
) -> Result<Image, PilError> {
    use crate::compute::registry::support::{
        OperationId, OperationModeTransition, OperationTransitionSource,
    };

    let result = match composition.transitions {
        [
            OperationModeTransition {
                operation: OperationId::Convert,
                source: OperationTransitionSource::Input,
                target: Mode::ImageLab8,
            },
        ] => Image::push_op(
            image,
            PipelineOp::Convert {
                mode: Mode::ImageLab8,
                matrix: None,
                dither: None,
            },
        ),
        [
            OperationModeTransition {
                operation: OperationId::ConvertLab,
                source: OperationTransitionSource::Input,
                target: Mode::ImageLab8,
            },
        ] => push_convert_lab(image),
        [
            OperationModeTransition {
                operation: OperationId::Convert,
                source: OperationTransitionSource::Input,
                target: Mode::ImageRgba8,
            },
            OperationModeTransition {
                operation: OperationId::ConvertLab,
                source: OperationTransitionSource::Previous,
                target: Mode::ImageLab8,
            },
        ] => {
            let normalized = match route {
                Some(route) => {
                    image.convert_with_execution_route(Mode::ImageRgba8, None, None, route)?
                }
                None => image.convert_with_execution_context(
                    Mode::ImageRgba8,
                    None,
                    None,
                    context.unwrap_or_else(|| image.cpu_arch_execution_route_advisory().1),
                )?,
            };
            push_convert_lab(&normalized)
        }
        _ => {
            return Err(PilError::InternalError(
                "Convert LAB composition has invalid child transitions".into(),
            ));
        }
    };
    Ok(with_convert_route(result, context, route))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn push_convert_lab(image: &Image) -> Image {
    Image::push_op(
        image,
        PipelineOp::ConvertLab {
            icc_profile: crate::lab::identity_profile().into(),
        },
    )
}

// VERIFY: source=reviewed@2026-12-06; matrix=source-reconciled; parity=pending; benchmark=pending
fn execute_matrix_conversion(
    image: &Image,
    target_mode: Mode,
    matrix: &[f64],
    context: Option<crate::compute::ExecutionContext>,
    route: Option<CpuExecutionRoute>,
) -> Result<Image, PilError> {
    let (materialized, mut operation_receipts) =
        image.materialized_shared_for_ops_with_receipts()?;
    execute_matrix_conversion_from_source(
        image,
        materialized.as_ref(),
        target_mode,
        matrix,
        &mut operation_receipts,
        context,
        route,
    )
}

// VERIFY: source=reviewed@2026-12-06; matrix=source-reconciled; parity=pending; benchmark=pending
fn execute_matrix_conversion_from_source(
    image: &Image,
    materialized: &DynamicImage,
    target_mode: Mode,
    matrix: &[f64],
    operation_receipts: &mut crate::compute::PipelineOperationTelemetryCapture,
    context_override: Option<crate::compute::ExecutionContext>,
    route_override: Option<CpuExecutionRoute>,
) -> Result<Image, PilError> {
    // The LAB matrix extension requires twelve coefficients to produce one
    // RGB sample before the direct LAB kernel runs.
    if !matches!(
        target_mode,
        Mode::ImageLuma8 | Mode::ImageRgb8 | Mode::ImageLab8
    ) {
        return Err(PilError::ValueError("illegal conversion".into()));
    }
    let operation = PipelineOp::Convert {
        mode: target_mode,
        matrix: Some(matrix.to_vec().into()),
        dither: None,
    };
    let inputs = crate::compute::registry::support::OperationInputs {
        image: materialized,
        palette: crate::compute::registry::support::PaletteInput::default(),
    };
    // Matrix conversion is currently CPU-owned. Preserve an explicit SIMD
    // request and its architecture context; GPU-selected execution keeps that
    // original request while recording the CPU fallback architecture.
    // TODO(pillow-rs#brg0): route an active GPU request through a GPU-owned
    // matrix strategy when that backend declares this operation.
    let (requested_backend, routed_context) = match route_override {
        Some(route) => (route.requested_backend(), route.context()),
        None => image.cpu_arch_execution_route()?,
    };
    let context = context_override.unwrap_or(routed_context);
    let fallback_reason = (requested_backend == Some(crate::compute::Backend::Gpu)).then(|| {
        format!(
            "GPU matrix Convert has no strategy; used CPU {:?}",
            context.architecture()
        )
    });
    let result = crate::compute::execute_eager_cpu_arch_image_operation_with_context_and_receipts(
        "Convert",
        materialized,
        context,
        requested_backend,
        fallback_reason,
        operation_receipts,
        |context| {
            let prepared = crate::compute::registry::prepare_cpu(&operation, inputs, context)?;
            let selection = *prepared.selection();
            prepared.execute().map(|output| (output, selection))
        },
    )?;
    image.from_mode_changed_dynamic_with_mode(result, target_mode)
}

impl Image {
    // VERIFY: source=reviewed@2027-01-01/convert-public; parity=pending; benchmark=pending
    pub(super) fn execute_standard_convert(
        &self,
        target_mode: Mode,
        transparency: Option<ConvertTransparencyPreflight>,
        dither: DitherInput,
        context: Option<crate::compute::ExecutionContext>,
        route: Option<crate::compute::CpuExecutionRoute>,
    ) -> Result<ConvertInputOutput, PilError> {
        let source_mode = self.mode_identity()?;
        let dither = normalize_convert_dither(dither)?;
        let source = self.convert_source_with_palette_alpha(transparency.as_ref(), context)?;
        let image = match route {
            Some(route) => {
                source.convert_with_execution_route(target_mode, None, dither.as_deref(), route)
            }
            None => source.convert(target_mode, None, dither.as_deref(), None, None),
        }?;
        let mut output =
            self.finish_convert_transparency(image, target_mode, transparency, false)?;
        // ImageCms constructs fresh info containing the output profile.
        output.copy_source_info = !(target_mode == Mode::ImageLab8
            || (source_mode == Mode::ImageLab8
                && matches!(
                    target_mode,
                    Mode::ImageRgb8 | Mode::ImageRgba8 | Mode::ImageRgbx8
                )));
        Ok(output)
    }
}
