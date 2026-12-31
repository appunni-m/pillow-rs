//! Public Image quantization inputs and CPU strategy routing.

use crate::compute::PipelineOperationTelemetryCapture;
use crate::error::PilError;
use crate::image::Image;
use crate::raster::Mode;

use super::input::QuantizePalette;

impl Image {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Applies Pillow's public quantize defaults and validation before the
    /// algorithm-specific implementation runs.
    pub fn quantize_with_input(
        &self,
        colors: Option<i32>,
        method: Option<i32>,
        kmeans: Option<i32>,
        palette: QuantizePalette,
        dither: Option<bool>,
    ) -> Result<Image, PilError> {
        self.quantize_with_visible_mode(colors, method, kmeans, palette, dither, None)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pass@migration-parity-8c3385ccbd7043bcbc13eebfa0daf52f; benchmark=pending
    /// Host-adapter entry retaining a wrapper-visible Mode for Pillow's
    /// supplied-palette admission while execution still reads DynamicImage.
    #[doc(hidden)]
    pub fn quantize_with_visible_mode(
        &self,
        colors: Option<i32>,
        method: Option<i32>,
        kmeans: Option<i32>,
        palette: QuantizePalette,
        dither: Option<bool>,
        visible_mode: Option<Mode>,
    ) -> Result<Image, PilError> {
        self.quantize_with_visible_mode_and_context(
            colors,
            method,
            kmeans,
            palette,
            dither,
            visible_mode,
            None,
        )
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Quantizes while retaining the route captured by the Pillow wrapper.
    #[doc(hidden)]
    pub fn quantize_with_visible_mode_and_context(
        &self,
        colors: Option<i32>,
        method: Option<i32>,
        kmeans: Option<i32>,
        palette: QuantizePalette,
        dither: Option<bool>,
        visible_mode: Option<Mode>,
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Image, PilError> {
        self.quantize_with_visible_mode_route_context(
            colors,
            method,
            kmeans,
            palette,
            dither,
            visible_mode,
            execution_context,
            None,
        )
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Quantizes using the caller's requested backend and resolved architecture.
    #[doc(hidden)]
    pub(crate) fn quantize_with_visible_mode_and_route(
        &self,
        colors: Option<i32>,
        method: Option<i32>,
        kmeans: Option<i32>,
        palette: QuantizePalette,
        dither: Option<bool>,
        visible_mode: Option<Mode>,
        route: crate::compute::CpuExecutionRoute,
    ) -> Result<Image, PilError> {
        self.quantize_with_visible_mode_route_context(
            colors,
            method,
            kmeans,
            palette,
            dither,
            visible_mode,
            Some(route.context()),
            Some(route),
        )
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn quantize_with_visible_mode_route_context(
        &self,
        colors: Option<i32>,
        method: Option<i32>,
        kmeans: Option<i32>,
        palette: QuantizePalette,
        dither: Option<bool>,
        visible_mode: Option<Mode>,
        execution_context: Option<crate::compute::ExecutionContext>,
        route: Option<crate::compute::CpuExecutionRoute>,
    ) -> Result<Image, PilError> {
        let colors = colors.unwrap_or(256);
        let source_mode = self.mode_identity()?;
        let has_supplied_palette = !matches!(&palette, QuantizePalette::None);
        let admission_mode = if has_supplied_palette {
            visible_mode.unwrap_or(source_mode)
        } else {
            source_mode
        };
        let method = method.map(|method| method as u32).unwrap_or_else(|| {
            crate::compute::pool_cpu::ops::imageops::ops::default_method(admission_mode)
        });
        crate::compute::pool_cpu::ops::imageops::ops::validate_pillow_rgba_method(
            admission_mode,
            method,
        )?;
        if has_supplied_palette {
            let palette_image = match &palette {
                QuantizePalette::Image(palette_image) => {
                    if palette_image.mode_identity()? != Mode::ImagePalette8 {
                        return Err(PilError::ValueError(
                            "bad mode for palette image".to_owned(),
                        ));
                    }
                    if !palette_image.has_nonempty_palette() {
                        return Err(PilError::ValueError("empty palette".to_owned()));
                    }
                    Some(palette_image.as_ref())
                }
                QuantizePalette::NoAttachedPalette => {
                    return Err(PilError::ValueError("empty palette".to_owned()));
                }
                QuantizePalette::Other => {
                    return Err(PilError::TypeError(
                        "palette must be a supported Pillow-rs Image".to_owned(),
                    ));
                }
                QuantizePalette::None => {
                    return Err(PilError::InternalError(
                        "Quantize palette argument state did not match its presence".into(),
                    ));
                }
            };
            crate::compute::pool_cpu::ops::imageops::ops::validate_palette_source_mode(
                admission_mode,
            )?;
            let output = self.quantize_to_palette(
                palette_image,
                colors as u32,
                method,
                dither.unwrap_or(true),
                visible_mode,
                execution_context,
                route,
            )?;
            return Ok(self.carry_compatibility_icc_profile(output));
        }
        let kmeans = kmeans.unwrap_or(0);
        crate::compute::pool_cpu::ops::imageops::ops::validate_kmeans_count(i64::from(kmeans))?;
        match route {
            Some(route) => self.quantize_with_execution_route(
                colors as u32,
                kmeans as u32,
                None,
                dither.unwrap_or(true),
                method,
                route,
            ),
            None => self.quantize_with_execution_context(
                colors as u32,
                kmeans as u32,
                None,
                dither.unwrap_or(true),
                method,
                execution_context,
            ),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn carry_compatibility_icc_profile(&self, mut output: Image) -> Image {
        let Some(profile) = self.compatibility_icc_profile_shared() else {
            return output;
        };
        match &mut output {
            Image::Loaded(data) => data.compatibility_icc_profile = Some(profile),
            Image::Paletted(data) => data.compatibility_icc_profile = Some(profile),
            Image::Pipeline {
                compatibility_icc_profile,
                ..
            } => *compatibility_icc_profile = Some(profile),
            Image::Bytes { .. } => {}
        }
        output
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    /// Maps an RGB or L image through a supplied P palette or Pillow's default.
    ///
    /// Pillow's `Image.quantize(palette=...)` preserves the reference palette
    /// and uses its entries as destination colors; an absent table uses the
    /// source-mode L or WEB palette instead.
    fn quantize_to_palette(
        &self,
        palette_image: Option<&Image>,
        colors: u32,
        method: u32,
        dither: bool,
        visible_mode: Option<Mode>,
        execution_context: Option<crate::compute::ExecutionContext>,
        route: Option<crate::compute::CpuExecutionRoute>,
    ) -> Result<Image, PilError> {
        let routed_image = route.map_or_else(
            || {
                execution_context.map_or_else(
                    || self.clone(),
                    |context| self.clone().with_execution_context(context),
                )
            },
            |route| {
                self.clone().with_backend_and_execution_context(
                    Some(route.child_backend()),
                    route.context(),
                )
            },
        );
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
        let image = routed_image.materialize()?;
        operation_receipts.capture();
        let (requested_backend, routed_context) = match route {
            Some(route) => (route.requested_backend(), route.context()),
            None => routed_image.cpu_arch_execution_route_advisory(),
        };
        let context = execution_context.unwrap_or(routed_context);
        let routed_palette = palette_image.map(|palette| match route {
            Some(route) => palette
                .clone()
                .with_backend_and_execution_context(Some(route.child_backend()), route.context()),
            None => execution_context.map_or_else(
                || palette.clone(),
                |context| palette.clone().with_execution_context(context),
            ),
        });
        let output = with_quantize_receipt(operation_receipts, requested_backend, || {
            crate::compute::pool_cpu::ops::imageops::ops::execute_with_palette(
                &image,
                routed_palette.as_ref(),
                colors,
                method,
                dither,
                visible_mode,
                &context,
            )
        })?;
        Ok(bind_quantize_output_route(output, self, route, context))
    }

    // TODO(pillow-rs#3ptb): add direct Rust expected-output coverage for the
    // supplied-palette/dither route and its mode/fault ordering.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Reduces the image to a `P` image with at most `colors` palette entries.
    ///
    /// L, P, and RGB images use Pillow's selected palette-reduction method;
    /// P samples are resolved through the attached palette. RGBA images use
    /// the default Pillow fast-octree path. RGBa uses an alpha-aware octree
    /// through its CoreOnly strategy. RGBX ignores its unused padding byte and
    /// uses an RGB-only quantizer. LA, La, PA, LA16, RGBA16, and RGBA32F use
    /// native alpha-aware quantization. Other declared CoreOnly modes use their
    /// exact-mode Default strategy and read native samples directly;
    /// these Rust extensions are not Pillow-defined behavior. The result
    /// carries palette indices plus palette data matching the selected mode
    /// strategy.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when `colors` is outside 1..=256, or
    /// another [`PilError`] when materialization fails.
    pub fn quantize(
        &self,
        colors: u32,
        kmeans: u32,
        palette: Option<&Image>,
        dither: bool,
        method: u32,
    ) -> Result<Image, PilError> {
        self.quantize_with_execution_context(colors, kmeans, palette, dither, method, None)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Reduces colors using a route captured by the Pillow wrapper.
    #[doc(hidden)]
    pub fn quantize_with_execution_context(
        &self,
        colors: u32,
        kmeans: u32,
        palette: Option<&Image>,
        dither: bool,
        method: u32,
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Image, PilError> {
        self.quantize_with_route_context(
            colors,
            kmeans,
            palette,
            dither,
            method,
            execution_context,
            None,
        )
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Quantizes under an explicitly injected backend and architecture route.
    #[doc(hidden)]
    pub(crate) fn quantize_with_execution_route(
        &self,
        colors: u32,
        kmeans: u32,
        palette: Option<&Image>,
        dither: bool,
        method: u32,
        route: crate::compute::CpuExecutionRoute,
    ) -> Result<Image, PilError> {
        self.quantize_with_route_context(
            colors,
            kmeans,
            palette,
            dither,
            method,
            Some(route.context()),
            Some(route),
        )
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn quantize_with_route_context(
        &self,
        colors: u32,
        kmeans: u32,
        palette: Option<&Image>,
        dither: bool,
        method: u32,
        execution_context: Option<crate::compute::ExecutionContext>,
        route: Option<crate::compute::CpuExecutionRoute>,
    ) -> Result<Image, PilError> {
        if let Some(palette_image) = palette {
            let source_mode = self.mode_identity()?;
            crate::compute::pool_cpu::ops::imageops::ops::validate_pillow_rgba_method(
                source_mode,
                method,
            )?;
            if palette_image.mode_identity()? != Mode::ImagePalette8 {
                return Err(PilError::ValueError(
                    "bad mode for palette image".to_owned(),
                ));
            }
            if !palette_image.has_nonempty_palette() {
                return Err(PilError::ValueError("empty palette".to_owned()));
            }
            crate::compute::pool_cpu::ops::imageops::ops::validate_palette_source_mode(
                source_mode,
            )?;
            let output = self.quantize_to_palette(
                Some(palette_image),
                colors,
                method,
                dither,
                Some(source_mode),
                execution_context,
                route,
            )?;
            return Ok(self.carry_compatibility_icc_profile(output));
        }

        let routed_image = route.map_or_else(
            || {
                execution_context.map_or_else(
                    || self.clone(),
                    |context| self.clone().with_execution_context(context),
                )
            },
            |route| {
                self.clone().with_backend_and_execution_context(
                    Some(route.child_backend()),
                    route.context(),
                )
            },
        );
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
        let image = routed_image.materialize()?;
        operation_receipts.capture();
        let palette = routed_image.palette_input();
        let (requested_backend, routed_context) = match route {
            Some(route) => (route.requested_backend(), route.context()),
            None => routed_image.cpu_arch_execution_route_advisory(),
        };
        let context = execution_context.unwrap_or(routed_context);
        let output = with_quantize_receipt(operation_receipts, requested_backend, || {
            let prepared = crate::compute::pool_cpu::ops::imageops::ops::prepare_quantize(
                &image, palette, colors, kmeans, method, &context,
            )?;
            let selection = *prepared.selection();
            Ok((prepared.execute()?, selection))
        })?;
        let output = bind_quantize_output_route(output, self, route, context);
        Ok(self.carry_compatibility_icc_profile(output))
    }
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
fn bind_quantize_output_route(
    output: Image,
    source: &Image,
    route: Option<crate::compute::CpuExecutionRoute>,
    context: crate::compute::ExecutionContext,
) -> Image {
    output.with_backend_and_execution_context(
        route
            .map(crate::compute::CpuExecutionRoute::child_backend)
            .or_else(|| source.backend()),
        context,
    )
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn with_quantize_receipt(
    mut operation_receipts: PipelineOperationTelemetryCapture,
    requested_backend: Option<crate::compute::Backend>,
    execute: impl FnOnce() -> Result<
        (Image, crate::compute::registry::support::StrategySelection),
        PilError,
    >,
) -> Result<Image, PilError> {
    if !crate::compute::Backend::pipeline_telemetry_enabled() {
        return execute().map(|(image, _)| image);
    }
    // This timing/resource sample covers terminal Quantize; ordered source
    // graph operation receipts are restored separately.
    let telemetry =
        crate::compute::begin_eager_cpu_operation_telemetry("Quantize", requested_backend);
    operation_receipts.restore();
    match execute() {
        Ok((image, selection)) => {
            let output_bytes = match &image {
                Image::Paletted(data) => data.indices.as_bytes().len(),
                _ => 0,
            };
            crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                telemetry,
                output_bytes,
                "Quantize",
                selection,
            );
            Ok(image)
        }
        Err(error) => {
            crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
            Err(error)
        }
    }
}
