//! Pillow-compatible entropy methods for [`Image`].

use crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::{
    prepare_entropy_histogram, prepare_entropy_histogram_with_extrema, prepare_entropy_mask,
};
use crate::compute::registry::support::StrategySelection;
use crate::compute::{Backend, PipelineOperationTelemetryCapture};
use crate::error::PilError;
use crate::ops::analysis::HistogramExtrema;

use super::Image;

// NO_PILLOW_SUPPORT: CoreOnly high-depth modes use the same native sample
// Histogram extension as their exact-mode Histogram implementation.

impl Image {
    /// Returns Shannon entropy using Pillow-compatible per-band histograms.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization fails.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn entropy(&self) -> Result<f64, PilError> {
        self.entropy_with_mask(None)
    }

    /// Computes entropy with an optional native `I`/`F` histogram range.
    // NO_PILLOW_SUPPORT: Pillow's public `Image.entropy` accepts a mask only.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn entropy_with_extrema(&self, extrema: Option<HistogramExtrema>) -> Result<f64, PilError> {
        self.entropy_with_mask_and_extrema(None, extrema)
    }

    /// Computes entropy over pixels where an optional mask is non-zero,
    /// matching Pillow's masked-entropy semantics.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn entropy_with_mask(&self, mask: Option<&Image>) -> Result<f64, PilError> {
        self.entropy_with_mask_and_extrema(mask, None)
    }

    /// Computes entropy from the selected native histogram, ignoring extrema
    /// when a mask is present.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn entropy_with_mask_and_extrema(
        &self,
        mask: Option<&Image>,
        extrema: Option<HistogramExtrema>,
    ) -> Result<f64, PilError> {
        self.entropy_with_mask_and_extrema_with_context(mask, extrema, None)
    }

    /// Computes entropy with a route captured by the Pillow wrapper.
    // VERIFY: source=reviewed@2027-01-02/entropy-child-receipt; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn entropy_with_mask_and_extrema_with_context(
        &self,
        mask: Option<&Image>,
        extrema: Option<HistogramExtrema>,
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<f64, PilError> {
        let routed_image = execution_context.map_or_else(
            || self.clone(),
            |context| self.clone().with_execution_context(context),
        );
        let known_zero_fill = matches!(
            &routed_image,
            Image::Loaded(data) if data.known_zero_fill,
        );
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
        let image = routed_image.materialized_shared()?;
        operation_receipts.capture();
        let routed_mask = mask.map(|mask| {
            execution_context.map_or_else(
                || mask.clone(),
                |context| mask.clone().with_execution_context(context),
            )
        });
        let mask_image = routed_mask
            .as_ref()
            .map(Image::materialized_shared)
            .transpose()?;
        operation_receipts.capture();
        let prepared_mask = prepare_entropy_mask(image.as_ref(), mask_image)?;
        let mask_raw = prepared_mask.raw();
        let (requested_backend, routed_context) = routed_image.cpu_arch_execution_route_advisory();
        let context = execution_context.unwrap_or(routed_context);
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
        let telemetry = if Backend::pipeline_telemetry_enabled() {
            // This timing/resource sample covers the terminal scan; ordered
            // source and mask graph operation receipts are restored separately.
            let telemetry =
                crate::compute::begin_eager_cpu_operation_telemetry("Entropy", requested_backend);
            operation_receipts.restore();
            Some(telemetry)
        } else {
            None
        };
        let result: Result<(f64, StrategySelection), PilError> = (|| {
            let (prepared, selection) = if let Some(extrema) = extrema {
                prepare_entropy_histogram_with_extrema(&image, mask_raw, Some(extrema), &context)?
            } else {
                prepare_entropy_histogram(&image, mask_raw, &context)?
            };
            let zero_fill_entropy =
                (known_zero_fill && mask_raw.is_none() && image.width() > 0 && image.height() > 0)
                    .then(|| entropy_for_equal_channel_bins(image.mode()))
                    .flatten();
            let entropy = match zero_fill_entropy {
                Some(entropy) => entropy,
                None => {
                    crate::compute::record_pipeline_operation_selection(prepared.selection());
                    entropy_from_bins(&prepared.execute()?)
                }
            };
            Ok((entropy, selection))
        })();
        if let Some(telemetry) = telemetry {
            match result {
                Ok((entropy, selection)) => {
                    crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                        telemetry,
                        std::mem::size_of::<f64>(),
                        "Entropy",
                        selection,
                    );
                    Ok(entropy)
                }
                Err(error) => {
                    crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
                    Err(error)
                }
            }
        } else {
            result.map(|(entropy, _)| entropy)
        }
    }
}
// NOTE: Native ARM public probes cover empty masks and multi-band distributions.
// Native x86 accumulation remains subject to its own oracle comparison.
// TODO(pillow-rs#3ptb): confirm the distribution probes on native x86.
// TODO(pillow-rs#3ptb): handle per-bin count overflow if callers raise
// MAX_PIXELS beyond the u32 Histogram representation.
// VERIFY: source=reviewed@2027-01-02/entropy-distributions; parity=pass@2027-01-02/native-arm64-entropy-distributions; benchmark=pending
fn entropy_from_bins(bins: &[u32]) -> f64 {
    let total = bins.iter().map(|&count| u64::from(count)).sum::<u64>() as f64;
    if total == 0.0 {
        // Pillow divides zero bins by a zero total; NaN then survives its
        // `p != 0` check and propagates through the logarithm.
        return f64::NAN;
    }
    let mut entropy = 0.0f64;
    for &count in bins {
        if count > 0 {
            let probability = f64::from(count) / total;
            // Pillow's native ARM build contracts this update; the Linux x86
            // build rounds the multiplication before the addition.
            entropy = entropy_accumulate(probability * probability.ln(), entropy);
        }
    }
    -entropy
}

// VERIFY: source=reviewed@2027-01-02/entropy-architecture; parity=pending; benchmark=pending
fn entropy_accumulate(contribution: f64, entropy: f64) -> f64 {
    #[cfg(target_arch = "aarch64")]
    {
        contribution.mul_add(std::f64::consts::LOG2_E, entropy)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        contribution * std::f64::consts::LOG2_E + entropy
    }
}

/// Computes the combined-histogram entropy of non-empty zero-filled RGB/CMYK.
// VERIFY: source=reviewed@2027-01-02/entropy-equal-bands; parity=pass@2027-01-02/native-arm64-entropy-distributions; benchmark=pending
fn entropy_for_equal_channel_bins(mode: crate::raster::Mode) -> Option<f64> {
    let (band_count, probability): (u32, f64) = match mode {
        crate::raster::Mode::ImageRgb8 => (3, 1.0 / 3.0),
        crate::raster::Mode::ImageCmyk8 => (4, 0.25),
        _ => return None,
    };
    let contribution = probability * probability.ln();
    let mut entropy = 0.0f64;
    for _ in 0..band_count {
        entropy = entropy_accumulate(contribution, entropy);
    }
    Some(-entropy)
}
