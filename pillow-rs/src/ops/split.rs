//! Channel split operations.
// TODO(pillow-rs#3ptb): verify child selection/fallback receipts, metadata,
// GPU-to-host identity fallback, and lazy output identity. Palette-bearing
// Split materializes its parent before creating children; cloned Pipeline
// values share that parent's materialization cache, so child ExtractBand does
// not rerun upstream pixel work. The separate flattened-prefix cache remains
// disabled across palette boundaries to preserve raw index/alpha samples.
// Loaded and Bytes/Pipeline caches successful at call entry report
// `native-identity`; Paletted and cached Bytes P copies report `native-copy`;
// none selects an architecture. Lazy identity routes preserve source graph
// receipts before the terminal identity/copy receipt. Multiband ExtractBand
// selection remains deferred until a returned child is used.
// OperationSupport exposes each mode's palette copy, identity copy, or
// per-band ExtractBand child route.

use crate::compute::registry::support::OperationId;
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::DynamicImage;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn split_identity_source(image: &Image, cached_at_entry: bool) -> Option<(&DynamicImage, bool)> {
    match image {
        Image::Loaded(data) => Some((data.image.as_ref(), true)),
        Image::Paletted(data) => Some((&data.indices, false)),
        Image::Bytes { materialized, .. } if cached_at_entry => {
            let image = materialized.get()?.as_ref().ok()?;
            Some((
                image.as_ref(),
                image.mode() != crate::raster::Mode::ImagePalette8,
            ))
        }
        Image::Pipeline { materialized, .. } if cached_at_entry => {
            let image = materialized.get()?.as_ref().ok()?;
            Some((image.as_ref(), true))
        }
        Image::Bytes { .. } | Image::Pipeline { .. } => None,
    }
}

// VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
fn split_identity_copy(image: &Image) -> Result<Vec<Image>, PilError> {
    let mut band = image.materialized_branch()?;
    match &mut band {
        Image::Loaded(data) => data.source_format = None,
        Image::Paletted(data) => data.source_format = None,
        _ => {}
    }
    let mut bands = crate::checked_dims::try_vec_with_capacity(1)?;
    bands.push(band);
    Ok(bands)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn split_child_source(image: &Image, mode: crate::raster::Mode) -> Result<Image, PilError> {
    let palette_samples = matches!(
        mode,
        crate::raster::Mode::ImagePalette8 | crate::raster::Mode::ImagePaletteAlpha8
    );
    if matches!(image, Image::Pipeline { .. }) && !palette_samples {
        image.materialized_branch()
    } else {
        Ok(image.clone())
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn split_extract_band_child(image: &Image, source: &Image, index: u8) -> Image {
    let child = Image::push_op(source, PipelineOp::ExtractBand { index });
    match image.injected_execution_context() {
        Some(context) => child.with_backend_and_execution_context(image.backend(), context),
        None => match image.backend() {
            Some(backend) => child.use_backend(backend),
            None => child,
        },
    }
}

impl Image {
    /// Splits the image into one image per logical band.
    ///
    /// `P` images return a single paletted clone. Other single-band modes
    /// return one same-mode copy, preserving packed or typed sample storage.
    /// This matches Pillow's public wrapper, which copies one-band images
    /// before calling the lower-level split primitive. Multiband modes return
    /// lazy pipeline images. Internal high-depth modes preserve their native
    /// `I;16` or `F` scalar samples in each band.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when materialization is needed to determine band
    /// count and that materialization fails.
    // VERIFY: source=reviewed@2026-12-15; allocation=fallible; parity=pending; benchmark=pending
    pub fn split(&self) -> Result<Vec<Image>, PilError> {
        let cached_at_entry = self.is_materialized();
        let mode = self.mode_identity()?;
        let route = OperationId::Split.support().route_for_mode(mode);
        route.prepared_support().validate_mode()?;
        // PIL: P-mode has one band, and split() returns a copy preserving the
        // indexed mode and palette.  Encoded P inputs are still represented as
        // lazy Image::Bytes until their first operation, so checking only the
        // concrete Paletted variant would lose the mode and turn the result
        // into L during the ExtractBand path.
        // Use the exact raster identity for logical band count. Pillow's band
        // names are intentionally absent for CoreOnly modes, which still have
        // native bands and must not be treated as zero-band images.
        if route.has_copy_path() {
            if let Some((input, shares_pixels)) = split_identity_source(self, cached_at_entry) {
                let requested_backend = crate::compute::Backend::pipeline_telemetry_enabled()
                    .then(|| self.cpu_arch_execution_route_advisory().0)
                    .flatten();
                let copy = || split_identity_copy(self);
                return if shares_pixels {
                    crate::compute::execute_eager_native_identity_result(
                        "Split",
                        input,
                        requested_backend,
                        copy,
                    )
                } else {
                    crate::compute::execute_eager_native_copy_result(
                        "Split",
                        input,
                        requested_backend,
                        copy,
                    )
                };
            }
            let mut operation_receipts = crate::compute::PipelineOperationTelemetryCapture::begin();
            let input = self.materialized_shared()?;
            operation_receipts.capture();
            let requested_backend = crate::compute::Backend::pipeline_telemetry_enabled()
                .then(|| self.cpu_arch_execution_route_advisory().0)
                .flatten();
            let copy = || split_identity_copy(self);
            let copies_palette_indices =
                matches!(self, Image::Bytes { .. }) && mode == crate::raster::Mode::ImagePalette8;
            return if copies_palette_indices {
                crate::compute::execute_eager_native_copy_result_with_receipts(
                    "Split",
                    input.as_ref(),
                    requested_backend,
                    operation_receipts,
                    copy,
                )
            } else {
                crate::compute::execute_eager_native_identity_result_with_receipts(
                    "Split",
                    input.as_ref(),
                    requested_backend,
                    operation_receipts,
                    copy,
                )
            };
        }

        // Determine logical band count from the exact raster mode; shared
        // carriers such as RGB32F do not have the carrier's channel count.
        let mut operation_receipts = crate::compute::PipelineOperationTelemetryCapture::begin();
        let img = self.materialized_shared()?;
        operation_receipts.capture();
        let n_bands = usize::from(img.mode().band_count());
        let child = route.pipeline_children_per_band().ok_or_else(|| {
            PilError::InternalError("Split route omitted its per-band pipeline child".into())
        })?;

        // Split materializes a lazy parent to establish its exact band count.
        // Branch non-palette pipelines from those resolved pixels so a
        // mode-changing parent is not replayed once for every child.
        match child {
            OperationId::ExtractBand => {
                let source = split_child_source(self, mode)?;
                let mut children = crate::checked_dims::try_vec_with_capacity(n_bands)?;
                for index in 0..n_bands {
                    children.push(split_extract_band_child(self, &source, index as u8));
                }
                Ok(children)
            }
            _ => Err(PilError::InternalError(
                "Split route declared an unsupported pipeline child".into(),
            )),
        }
    }
}
