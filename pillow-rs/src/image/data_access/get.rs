use super::{
    DynamicImage, FormattedImageData, Image, PilError, PipelineOp, ScalarImageSamples,
    validated_band_index,
};
use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::compute::registry::support::StrategySelection;
use crate::compute::{Backend, PipelineOperationTelemetryCapture};
use crate::raster::Mode;

type GetDataExecutionRoute = (Option<Backend>, crate::compute::ExecutionContext);

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn with_getdata_receipt<T>(
    requested_backend: Option<Backend>,
    selection: StrategySelection,
    operation_receipts: &mut PipelineOperationTelemetryCapture,
    output_bytes: impl FnOnce(&T) -> usize,
    execute: impl FnOnce() -> Result<T, PilError>,
) -> Result<T, PilError> {
    // This timing/resource sample covers the terminal host read; ordered
    // source graph operation receipts are restored separately.
    let telemetry =
        crate::compute::begin_eager_cpu_operation_telemetry("GetData", requested_backend);
    operation_receipts.restore();
    match execute() {
        Ok(result) => {
            crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                telemetry,
                output_bytes(&result),
                "GetData",
                selection,
            );
            Ok(result)
        }
        Err(error) => {
            crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
            Err(error)
        }
    }
}

impl Image {
    // VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
    fn getdata_band(
        &self,
        image: &DynamicImage,
        band: i32,
        operation_receipts: &mut PipelineOperationTelemetryCapture,
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<Vec<u8>, PilError> {
        // Pillow validates the requested logical band before extracting it.
        // Keep this check in the core so every binding observes the same
        // contract instead of silently clamping to RGBA channel 3.
        let mode = image.mode();
        let band_index = validated_band_index(band, mode.band_count())?;
        if crate::compute::pool_cpu::ops::analysis::ops::supports_get_data_band_into(mode) {
            let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(
                image.width(),
                image.height(),
                1,
            )?;
            let mut output = dimensions.try_alloc_buffer()?;
            let terminal_mode = self.mode_identity()?;
            let expected = self.getdata_band_len_for_mode(terminal_mode, band)?;
            if output.len() != expected {
                return Err(PilError::InternalError(
                    "getdata band output length mismatch".into(),
                ));
            }
            let terminal_band_index =
                usize::try_from(band).expect("getdata band was validated as nonnegative");
            let backend_band =
                u8::try_from(terminal_band_index).expect("Pillow band indices fit in u8");
            self.write_getdata_band_into(
                terminal_mode,
                terminal_band_index,
                backend_band,
                &mut output,
                operation_receipts,
                execution_route,
                context_override,
            )?;
            return Ok(output);
        }

        // Scalar modes intentionally have no caller-owned band buffer API.
        // Select only their direct byte-conversion strategy; byte modes select
        // GetDataBandInto exactly once in the caller-owned path above.
        let (requested_backend, context) =
            self.selected_getdata_route(execution_route, context_override)?;
        let selection =
            crate::compute::pool_cpu::ops::analysis::ops::select_get_data_band(mode, &context)?;
        if selection.implementation.operation
            != crate::compute::registry::support::OperationId::GetDataBand
            || selection.implementation.mode != mode
        {
            return Err(PilError::InternalError(
                "GetDataBand selection did not match its DynamicImage mode".into(),
            ));
        }
        with_getdata_receipt(
            requested_backend,
            selection,
            operation_receipts,
            Vec::len,
            || {
                crate::compute::pool_cpu::ops::analysis::ops::get_data_band(
                    image, band_index, selection,
                )
            },
        )
    }

    /// Returns pixel data as a flat sequence of channel bytes.
    ///
    /// When `band` is `Some`, returns only that channel. Negative bands are not
    /// interpreted here; callers should pass a non-negative band index. Without
    /// `band`, bytes are returned in the current decoded image channel order.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization fails.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn getdata(&self, band: Option<i32>) -> Result<Vec<u8>, PilError> {
        self.getdata_with_context(band, None)
    }

    /// Returns flat pixel bytes using a host-captured CPU architecture route.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_with_context(
        &self,
        band: Option<i32>,
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Vec<u8>, PilError> {
        self.getdata_with_routes(band, None, execution_context)
    }

    /// Returns flat pixel bytes with the backend and architecture captured by a wrapper.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_with_execution_route(
        &self,
        band: Option<i32>,
        execution_route: Option<(Option<Backend>, crate::compute::ExecutionContext)>,
    ) -> Result<Vec<u8>, PilError> {
        self.getdata_with_routes(band, execution_route, None)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn getdata_with_routes(
        &self,
        band: Option<i32>,
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<Vec<u8>, PilError> {
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
        let img = self.materialized_shared()?;
        operation_receipts.capture();
        if let Some(band) = band {
            return self.getdata_band(
                &img,
                band,
                &mut operation_receipts,
                execution_route,
                context_override,
            );
        }
        let (requested_backend, context) =
            self.selected_getdata_route(execution_route, context_override)?;
        let selection =
            crate::compute::pool_cpu::ops::analysis::ops::select_get_data(img.mode(), &context)?;
        with_getdata_receipt(
            requested_backend,
            selection,
            &mut operation_receipts,
            Vec::len,
            || crate::compute::pool_cpu::ops::analysis::ops::get_data(img.as_ref(), selection),
        )
    }

    /// Return the number of samples produced by Pillow's formatted band read.
    ///
    /// This validates the same mode and band constraints as
    /// [`Image::getdata_formatted`]. For indexed `P` images, it reads the size
    /// from image metadata without materializing an image when its dimensions
    /// are already known. Callers can allocate the final host-owned byte buffer
    /// before asking the core to fill it.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when band selection is unsupported for
    /// the mode or the requested band is out of range. Other errors can occur
    /// while loading or materializing the image.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn getdata_band_len(&self, band: i32) -> Result<usize, PilError> {
        self.getdata_band_len_for_mode(self.mode_identity()?, band)
    }

    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    fn getdata_band_len_for_mode(&self, mode: Mode, band: i32) -> Result<usize, PilError> {
        let band_count =
            crate::compute::pool_cpu::ops::analysis::ops::get_data_band_into_count(mode)?;
        validated_band_index(band, band_count)?;
        let (width, height) = self.size()?;
        Ok(crate::checked_dims::CheckedDims::new_allow_empty(width, height, 1)?.total_pixels())
    }

    /// Borrow a directly stored single-band byte plane for a host binding to
    /// copy into its final immutable result object.
    ///
    /// This avoids materialization and a Rust-side copy for owned P, 1, and L
    /// images. The returned slice is a view of the image; bindings must copy
    /// it before returning so later image mutation cannot change a GetData
    /// snapshot.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn getdata_band_view(&self, band: i32) -> Result<Option<&[u8]>, PilError> {
        self.getdata_band_view_with_context(band, None)
    }

    /// Borrows a stored one-band byte plane under a wrapper-captured route.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_band_view_with_context(
        &self,
        band: i32,
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Option<&[u8]>, PilError> {
        self.getdata_band_view_with_routes(band, None, execution_context)
    }

    /// Borrows stored bytes under a captured backend/architecture route.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_band_view_with_execution_route(
        &self,
        band: i32,
        execution_route: Option<(Option<Backend>, crate::compute::ExecutionContext)>,
    ) -> Result<Option<&[u8]>, PilError> {
        self.getdata_band_view_with_routes(band, execution_route, None)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn getdata_band_view_with_routes(
        &self,
        band: i32,
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<Option<&[u8]>, PilError> {
        if band != 0 {
            return Ok(None);
        }
        let (requested_backend, context) =
            self.selected_getdata_route(execution_route, context_override)?;
        if requested_backend.is_some_and(|backend| backend != crate::compute::Backend::Cpu) {
            return Ok(None);
        }
        let mode = match self {
            Image::Paletted(_) => Mode::ImagePalette8,
            Image::Loaded(data) => data.image.mode(),
            _ => return Ok(None),
        };
        let selection =
            crate::compute::pool_cpu::ops::analysis::ops::select_get_data(mode, &context)?;
        let values = match self {
            Image::Paletted(data) => {
                crate::compute::pool_cpu::ops::analysis::ops::get_data_palette_indices_view(
                    data.indices.as_bytes(),
                    data.indices.width(),
                    data.indices.height(),
                    selection,
                )?
            }
            Image::Loaded(data) => {
                let Some(values) =
                    crate::compute::pool_cpu::ops::analysis::ops::get_data_band_byte_view(
                        data.image.as_ref(),
                        selection,
                    )?
                else {
                    return Ok(None);
                };
                values
            }
            _ => return Ok(None),
        };
        crate::compute::record_eager_cpu_operation_receipt_with_selection(
            "GetData",
            requested_backend,
            values.len(),
            "GetData borrows the exact native byte carrier",
            selection,
        );
        Ok(Some(values))
    }

    /// Fill a caller-owned buffer with Pillow's formatted band-read bytes.
    ///
    /// The buffer length must equal [`Image::getdata_band_len`] for the same
    /// band. This form lets host bindings write directly into their final
    /// bytes object without an intermediate Rust `Vec`.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when band selection is unsupported for
    /// the mode or the requested band is out of range, and
    /// [`PilError::InternalError`] when the output length is incorrect. Other
    /// errors can occur while loading or materializing the image.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn getdata_band_into(&self, band: i32, output: &mut [u8]) -> Result<(), PilError> {
        self.getdata_band_into_with_context(band, output, None)
    }

    /// Fills a host buffer using a wrapper-captured CPU architecture route.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_band_into_with_context(
        &self,
        band: i32,
        output: &mut [u8],
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<(), PilError> {
        self.getdata_band_into_with_routes(band, output, None, execution_context)
    }

    /// Fills a host buffer under a captured backend/architecture route.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_band_into_with_execution_route(
        &self,
        band: i32,
        output: &mut [u8],
        execution_route: Option<(Option<Backend>, crate::compute::ExecutionContext)>,
    ) -> Result<(), PilError> {
        self.getdata_band_into_with_routes(band, output, execution_route, None)
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn getdata_band_into_with_routes(
        &self,
        band: i32,
        output: &mut [u8],
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<(), PilError> {
        let mode = self.mode_identity()?;
        let expected = self.getdata_band_len_for_mode(mode, band)?;
        let band_index = usize::try_from(band).expect("getdata band was validated as nonnegative");
        let backend_band = u8::try_from(band_index).expect("Pillow band indices fit in u8");
        if output.len() != expected {
            return Err(PilError::InternalError(
                "getdata band output length mismatch".into(),
            ));
        }
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
        self.write_getdata_band_into(
            mode,
            band_index,
            backend_band,
            output,
            &mut operation_receipts,
            execution_route,
            context_override,
        )
    }

    // TODO(pillow-rs#3ptb): verify loaded and lazy GetDataBand routes for CPU
    // Default, every non-Default architecture, GPU, and fallbacks. Assert exact
    // outputs, ordered source receipts, selected implementation, and context.
    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn write_getdata_band_into(
        &self,
        mode: Mode,
        band_index: usize,
        backend_band: u8,
        output: &mut [u8],
        operation_receipts: &mut PipelineOperationTelemetryCapture,
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<(), PilError> {
        let (selected_backend, context) =
            self.selected_getdata_route(execution_route, context_override)?;
        if self.try_getdata_band_cpu_arch_sink(
            mode,
            backend_band,
            selected_backend,
            context,
            output,
        )? {
            return Ok(());
        }
        if self.try_getdata_band_backend(
            mode,
            backend_band,
            selected_backend,
            context,
            output,
            operation_receipts,
        )? {
            return Ok(());
        }

        let selection = crate::compute::pool_cpu::ops::analysis::ops::select_get_data_band_into(
            mode, &context,
        )?;
        self.write_getdata_band_cpu(
            band_index,
            selected_backend,
            context,
            selection,
            output,
            operation_receipts,
        )
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn selected_getdata_route(
        &self,
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<
        (
            Option<crate::compute::Backend>,
            crate::compute::ExecutionContext,
        ),
        PilError,
    > {
        match execution_route {
            Some(route) => Ok(route),
            None => self
                .cpu_arch_execution_route()
                .map(|(backend, context)| (backend, context_override.unwrap_or(context))),
        }
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn try_getdata_band_cpu_arch_sink(
        &self,
        mode: Mode,
        band: u8,
        selected_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
        output: &mut [u8],
    ) -> Result<bool, PilError> {
        let gpu_route_is_eligible = selected_backend == Some(crate::compute::Backend::Gpu)
            && crate::compute::pool_cpu::ops::analysis::ops::supports_get_data_band_terminal(
                mode,
                crate::compute::Backend::Gpu,
                &context,
            );
        let cpu_arch_route_is_eligible =
            crate::compute::pool_cpu::ops::analysis::ops::supports_get_data_band_terminal(
                mode,
                crate::compute::Backend::Cpu,
                &context,
            );
        if gpu_route_is_eligible || !cpu_arch_route_is_eligible || !matches!(self, Image::Loaded(_))
        {
            return Ok(false);
        }
        let image = self.materialized_shared()?;
        let operation = PipelineOp::ExtractBand { index: band };
        let handled = crate::compute::execute_eager_cpu_arch_bytes_with_context(
            "GetData",
            image.as_ref(),
            context,
            selected_backend,
            output,
            |context, output| {
                let prepared = crate::compute::registry::prepare_cpu(
                    &operation,
                    crate::compute::registry::support::OperationInputs {
                        image: image.as_ref(),
                        palette: crate::compute::registry::support::PaletteInput::default(),
                    },
                    context,
                )?;
                let selection = *prepared.selection();
                let Some(output_work) = prepared.execute_into(output)? else {
                    return Ok(None);
                };
                Ok(Some((selection, output_work)))
            },
        )?;
        Ok(handled.is_some())
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn try_getdata_band_backend(
        &self,
        mode: Mode,
        band: u8,
        selected_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
        output: &mut [u8],
        operation_receipts: &mut PipelineOperationTelemetryCapture,
    ) -> Result<bool, PilError> {
        if selected_backend == Some(crate::compute::Backend::Gpu)
            && self.try_getdata_band_terminal_route(
                mode,
                band,
                crate::compute::Backend::Gpu,
                context,
                output,
                operation_receipts,
            )?
        {
            return Ok(true);
        }
        if selected_backend != Some(crate::compute::Backend::Gpu)
            && context.backend() == crate::compute::Backend::Cpu
            && context.architecture() != crate::compute::Architecture::Default
            && self.try_getdata_band_terminal_route(
                mode,
                band,
                crate::compute::Backend::Cpu,
                context,
                output,
                operation_receipts,
            )?
        {
            return Ok(true);
        }
        Ok(false)
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn try_getdata_band_terminal_route(
        &self,
        mode: Mode,
        band: u8,
        backend: crate::compute::Backend,
        context: crate::compute::ExecutionContext,
        output: &mut [u8],
        operation_receipts: &mut PipelineOperationTelemetryCapture,
    ) -> Result<bool, PilError> {
        // TODO(pillow-rs#3ptb): Replace the GPU terminal branch with the
        // GPU-owned GetDataBand declaration that composes the CPU ExtractBand
        // child; keep ordinary CPU Architecture admission on the CPU contract.
        let supported =
            crate::compute::pool_cpu::ops::analysis::ops::supports_get_data_band_terminal(
                mode, backend, &context,
            );
        if !supported {
            return Ok(false);
        }

        // Keep terminal projection in the lazy graph so the selected strategy
        // can fuse it with pending image work and report its actual route. GPU
        // uses remain on the host path for P/LAB; their CPU architecture routes
        // are admitted only by the exact-mode ExtractBand declaration.
        // Keep the injected CPU Architecture available if the GPU route falls
        // back after this child pipeline has been pinned to the GPU.
        let extracted = Image::push_op(self, PipelineOp::ExtractBand { index: band })
            .with_backend_and_execution_context(Some(backend), context);
        let image = extracted.materialized_shared()?;
        operation_receipts.capture();
        operation_receipts.restore();
        let values = image.as_bytes();
        if values.len() != output.len() {
            return Err(PilError::InternalError(
                "getdata band backend output length mismatch".into(),
            ));
        }
        output.copy_from_slice(values);
        Ok(true)
    }

    // VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    fn write_getdata_band_cpu(
        &self,
        band: usize,
        selected_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
        selection: crate::compute::registry::support::StrategySelection,
        output: &mut [u8],
        operation_receipts: &mut PipelineOperationTelemetryCapture,
    ) -> Result<(), PilError> {
        let routed =
            (!self.is_materialized()).then(|| self.clone().with_execution_context(context));
        let source = routed.as_ref().unwrap_or(self);
        let image = match source {
            Image::Paletted(_) => None,
            _ => Some(source.materialized_shared()?),
        };
        operation_receipts.capture();
        let telemetry =
            crate::compute::begin_eager_cpu_operation_telemetry("GetData", selected_backend);
        operation_receipts.restore();
        let result = (|| {
            if let Image::Paletted(data) = source {
                return crate::compute::pool_cpu::ops::analysis::ops::get_data_palette_indices_band_into(
                    data.indices.as_bytes(),
                    data.indices.width(),
                    data.indices.height(),
                    band,
                    selection,
                    output,
                );
            }

            let Some(img) = image.as_deref() else {
                return Err(PilError::InternalError(
                    "GetData CPU band route omitted its materialized image".into(),
                ));
            };
            crate::compute::pool_cpu::ops::analysis::ops::get_data_band_into(
                img, band, selection, output,
            )
        })();
        if result.is_ok() {
            crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                telemetry,
                output.len(),
                "GetData",
                selection,
            );
        } else {
            crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
        }
        result
    }

    /// Returns `getdata` values with Pillow's scalar/multiband shape applied.
    ///
    /// The byte extraction and logical band count are core behavior. Host
    /// bindings should only convert [`FormattedImageData`] into their native
    /// list/tuple representation.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub fn getdata_formatted(&self, band: Option<i32>) -> Result<FormattedImageData, PilError> {
        self.getdata_formatted_with_context(band, None)
    }

    /// Returns Pillow-shaped data using a route captured by the host wrapper.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_formatted_with_context(
        &self,
        band: Option<i32>,
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<FormattedImageData, PilError> {
        self.getdata_formatted_with_routes(band, None, execution_context)
    }

    /// Returns Pillow-shaped data under a captured backend/architecture route.
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getdata_formatted_with_execution_route(
        &self,
        band: Option<i32>,
        execution_route: Option<(Option<Backend>, crate::compute::ExecutionContext)>,
    ) -> Result<FormattedImageData, PilError> {
        self.getdata_formatted_with_routes(band, execution_route, None)
    }

    // VERIFY: source=reviewed@2026-12-10; allocation=fallible-propagated; parity=pending; benchmark=pending
    fn getdata_formatted_with_routes(
        &self,
        band: Option<i32>,
        execution_route: Option<GetDataExecutionRoute>,
        context_override: Option<crate::compute::ExecutionContext>,
    ) -> Result<FormattedImageData, PilError> {
        let mode = self.mode_identity()?;
        if matches!(
            mode,
            Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
        ) {
            if band.is_some() {
                // Pillow's ImagingCore.getdata rejects every explicit band
                // selection for I;16 modes with the mode error, rather than
                // the generic index error used by ordinary multi-band images.
                return Err(PilError::ValueError("image has wrong mode".into()));
            }
            let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
            let image = self.materialized_shared()?;
            operation_receipts.capture();
            let (requested_backend, context) =
                self.selected_getdata_route(execution_route, context_override)?;
            let selection =
                crate::compute::pool_cpu::ops::analysis::ops::select_get_data(mode, &context)?;
            let values = with_getdata_receipt(
                requested_backend,
                selection,
                &mut operation_receipts,
                |values: &Vec<i32>| values.len().saturating_mul(std::mem::size_of::<i32>()),
                || {
                    crate::compute::pool_cpu::ops::analysis::ops::get_data_integer_samples(
                        image.as_ref(),
                        selection,
                    )
                },
            )?;
            return Ok(FormattedImageData::IntegerScalars(values));
        }
        if matches!(mode, Mode::ImageI32 | Mode::ImageF32) {
            if band.is_some() {
                return Err(PilError::ValueError("image has wrong mode".into()));
            }
            let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
            let image = self.materialized_shared()?;
            operation_receipts.capture();
            let (requested_backend, context) =
                self.selected_getdata_route(execution_route, context_override)?;
            let selection =
                crate::compute::pool_cpu::ops::analysis::ops::select_get_data(mode, &context)?;
            let (formatted, _) = with_getdata_receipt(
                requested_backend,
                selection,
                &mut operation_receipts,
                |result: &(FormattedImageData, usize)| result.1,
                || {
                    let samples =
                        crate::compute::pool_cpu::ops::analysis::ops::get_data_scalar_samples(
                            image.as_ref(),
                            selection,
                        )?;
                    let (formatted, output_bytes) = match samples {
                        ScalarImageSamples::Integer(values) => {
                            let output_bytes =
                                values.len().saturating_mul(std::mem::size_of::<i32>());
                            (FormattedImageData::IntegerScalars(values), output_bytes)
                        }
                        ScalarImageSamples::Float(values) => {
                            let output_bytes =
                                values.len().saturating_mul(std::mem::size_of::<f64>());
                            (FormattedImageData::FloatScalars(values), output_bytes)
                        }
                    };
                    Ok((formatted, output_bytes))
                },
            )?;
            return Ok(formatted);
        }
        let raw = self.getdata_with_routes(band, execution_route, context_override)?;
        if band.is_some() {
            return Ok(FormattedImageData::Scalars(raw));
        }

        let band_count = mode.band_count();
        if band_count == 1 {
            return Ok(FormattedImageData::Scalars(raw));
        }

        let mut components = try_vec_with_capacity(raw.len() / band_count)?;
        for pixel in raw.chunks_exact(band_count) {
            components.push(try_copy_slice(pixel)?);
        }
        Ok(FormattedImageData::Components(components))
    }
}
