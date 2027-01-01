//! Pillow-compatible Histogram wrapper.

use crate::compute::PipelineOperationTelemetryCapture;
use crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::prepare_histogram_mask;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::image::Image;
use crate::ops::analysis::HistogramExtrema;
use std::borrow::Cow;

impl Image {
    /// Computes a per-band 256-bin histogram.
    ///
    /// The returned vector is concatenated by band: all 256 bins for band 0,
    /// then all 256 bins for band 1, and so on.
    /// CoreOnly u16 modes map their full sample range to 256 bins using
    /// rounded scaling; CoreOnly f32 modes clamp to `[0, 1]` and round to the
    /// same bins. Both scan native samples without converting the raster.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization fails.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn histogram(&self) -> Result<Vec<u32>, PilError> {
        self.histogram_with_mask(None)
    }

    /// Computes a native `I`/`F` histogram with caller-supplied extrema.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn histogram_with_extrema(
        &self,
        extrema: Option<HistogramExtrema>,
    ) -> Result<Vec<u32>, PilError> {
        self.histogram_with_mask_and_extrema(None, extrema)
    }

    /// Computes a per-band histogram restricted to pixels where an optional
    /// mask is non-zero, matching Pillow's masked-histogram semantics.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn histogram_with_mask(&self, mask: Option<&Image>) -> Result<Vec<u32>, PilError> {
        self.histogram_with_mask_and_extrema(mask, None)
    }

    /// Computes a masked histogram, applying a native `I`/`F` range only when
    /// no mask is present.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn histogram_with_mask_and_extrema(
        &self,
        mask: Option<&Image>,
        extrema: Option<HistogramExtrema>,
    ) -> Result<Vec<u32>, PilError> {
        self.histogram_with_mask_and_extrema_with_context(mask, extrema, None)
    }

    /// Computes a masked histogram with a parent's captured CPU context.
    // VERIFY: source=reviewed@2027-01-02/histogram-route-reuse; parity=pass@2027-01-02/native-arm64-histogram-receipts; benchmark=pending
    #[doc(hidden)]
    pub fn histogram_with_mask_and_extrema_with_context(
        &self,
        mask: Option<&Image>,
        extrema: Option<HistogramExtrema>,
        context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Vec<u32>, PilError> {
        // Loaded storage has no pipeline to route. Avoid cloning its metadata
        // and resolving the global backend again for a supplied context.
        let routed_image = match (self, context) {
            (Image::Loaded(_) | Image::Paletted(_), _) | (_, None) => Cow::Borrowed(self),
            (_, Some(context)) => Cow::Owned(self.clone().with_execution_context(context)),
        };
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
        let image = routed_image.materialized_shared()?;
        operation_receipts.capture();
        let routed_mask = mask.map(|mask| {
            context.map_or_else(
                || mask.clone(),
                |context| mask.clone().with_execution_context(context),
            )
        });
        let mask_image = routed_mask
            .as_ref()
            .map(Image::materialized_shared)
            .transpose()?;
        operation_receipts.capture();
        let prepared_mask = prepare_histogram_mask(image.as_ref(), mask_image)?;
        let mask_raw = prepared_mask.raw();
        let telemetry_enabled = crate::compute::Backend::pipeline_telemetry_enabled();
        let (requested_backend, context) = match (context, telemetry_enabled) {
            (Some(context), false) => (None, context),
            (context, _) => {
                let (requested_backend, routed_context) = self.cpu_arch_execution_route_advisory();
                (requested_backend, context.unwrap_or(routed_context))
            }
        };
        let extrema = if mask_raw.is_some() {
            None
        } else {
            match (image.mode(), extrema) {
                (
                    crate::raster::Mode::ImageI32,
                    Some(value @ HistogramExtrema::ImageI32 { .. }),
                )
                | (
                    crate::raster::Mode::ImageF32,
                    Some(value @ HistogramExtrema::ImageF32 { .. }),
                ) => Some(value),
                (_, None) => None,
                _ => {
                    return Err(PilError::ValueError(
                        "histogram extrema do not match image mode".into(),
                    ));
                }
            }
        };
        let telemetry = if telemetry_enabled {
            // This timing/resource sample covers the terminal scan; ordered
            // source and mask graph operation receipts are restored separately.
            let telemetry =
                crate::compute::begin_eager_cpu_operation_telemetry("Histogram", requested_backend);
            operation_receipts.restore();
            Some(telemetry)
        } else {
            None
        };
        let result: Result<(Vec<u32>, StrategySelection), PilError> = (|| {
            let prepared =
                crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::prepare_histogram_with_extrema(
                    &image,
                    mask_raw,
                    extrema,
                    &context,
                )?;
            let selection = *prepared.selection();
            Ok((prepared.execute()?, selection))
        })();
        if let Some(telemetry) = telemetry {
            match result {
                Ok((histogram, selection)) => {
                    crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                        telemetry,
                        histogram.len().saturating_mul(std::mem::size_of::<u32>()),
                        "Histogram",
                        selection,
                    );
                    Ok(histogram)
                }
                Err(error) => {
                    crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
                    Err(error)
                }
            }
        } else {
            result.map(|(histogram, _)| histogram)
        }
    }
}
