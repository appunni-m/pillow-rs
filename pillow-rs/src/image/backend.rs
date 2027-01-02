//! Explicit backend selection and recursive pipeline locking for [`Image`].

use std::sync::Arc;

#[cfg(feature = "gpu")]
use image_slash_star::{ImageFormat, ImageInfo};

use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::DynamicImage;
#[cfg(feature = "gpu")]
use crate::raster::Mode;

use super::{Image, PipelineOps, materialization_cache};
#[cfg(feature = "gpu")]
use super::{
    MaterializationCache, PipelineModeCache, cached_pipeline_mode, declared_pipeline_mode,
};

#[cfg(feature = "gpu")]
fn gpu_dynamic_mode_name(image: &DynamicImage) -> Result<String, PilError> {
    super::mode_boundary::pillow_mode_name(image.mode())
        .map(str::to_owned)
        .ok_or_else(|| {
            PilError::ValueError(format!(
                "GPU graph does not support dynamic mode {:?}",
                image.mode()
            ))
        })
}

impl Image {
    /// Binds pending child pipelines to a caller-selected CPU architecture.
    ///
    /// Composed operations use this to keep their conversion, extraction, and
    /// blend children on the context selected at the public operation boundary.
    // TODO(pillow-rs#3ptb): recursive graph updates can clone shared Image nodes
    // and rebuild operation vectors through infallible allocation APIs.
    // VERIFY: source=reviewed@2027-01-02/owned-context-binding; allocation=TODO; parity=pass@2027-01-02/native-arm64-putpixel; benchmark=pending
    #[doc(hidden)]
    pub fn with_execution_context(mut self, context: crate::compute::ExecutionContext) -> Image {
        self.bind_execution_context(context);
        self
    }

    /// Updates an owned image's pending graph without cloning its root first.
    // VERIFY: source=reviewed@2027-01-02/owned-context-binding; parity=pass@2027-01-02/native-arm64-putpixel; benchmark=pending
    pub(crate) fn bind_execution_context(&mut self, context: crate::compute::ExecutionContext) {
        if self.injected_execution_context() != Some(context) {
            self.inject_execution_context_recursive(context);
        }
    }

    /// Returns the context attached to this pipeline node, if one was injected.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn injected_execution_context(&self) -> Option<crate::compute::ExecutionContext> {
        match self {
            Image::Pipeline { ops, .. } => ops.execution_context(),
            _ => None,
        }
    }

    /// Returns only an injected context that can govern CPU-owned work.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn injected_cpu_execution_context(&self) -> Option<crate::compute::ExecutionContext> {
        self.injected_execution_context()
            .filter(|context| context.backend() == crate::compute::Backend::Cpu)
    }

    // TODO(pillow-rs#3ptb): `Arc::make_mut`, `to_vec`, pipeline reconstruction,
    // and cache creation cannot return allocation errors from this route.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    fn inject_execution_context_recursive(&mut self, context: crate::compute::ExecutionContext) {
        // New operands are bound before insertion, so an identical recursive
        // context already covers this graph and its cached results stay valid.
        if self.injected_execution_context() == Some(context) {
            return;
        }
        let Image::Pipeline {
            source,
            ops,
            materialized,
            ..
        } = self
        else {
            return;
        };

        Arc::make_mut(source).inject_execution_context_recursive(context);
        let mut operations = ops.to_vec();
        for operation in &mut operations {
            Self::inject_op_execution_context_recursive(operation, context);
        }
        let operation_origins = if ops.has_operation_origins() {
            ops.operation_origins().to_vec()
        } else {
            Default::default()
        };
        let mut rebuilt = PipelineOps::from_vec_with_origins(operations, operation_origins)
            .with_palette_preservation(ops.preserves_palette())
            .with_execution_context(context);
        if ops.source_format_suppressed() {
            rebuilt.suppress_source_format();
        }
        if ops.source_info_suppressed() {
            rebuilt.suppress_source_info();
        }
        *ops = rebuilt;
        *materialized = materialization_cache();
    }

    // TODO(pillow-rs#3ptb): Arc copy-on-write may clone nested graph nodes.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    pub(super) fn inject_op_execution_context_recursive(
        operation: &mut PipelineOp,
        context: crate::compute::ExecutionContext,
    ) {
        match operation {
            PipelineOp::Add { other, .. }
            | PipelineOp::Subtract { other, .. }
            | PipelineOp::Multiply { other }
            | PipelineOp::Screen { other }
            | PipelineOp::Darker { other }
            | PipelineOp::Lighter { other }
            | PipelineOp::Difference { other }
            | PipelineOp::Overlay { other }
            | PipelineOp::HardLight { other }
            | PipelineOp::SoftLight { other }
            | PipelineOp::AddModulo { other }
            | PipelineOp::SubtractModulo { other }
            | PipelineOp::LogicalAnd { other }
            | PipelineOp::LogicalOr { other }
            | PipelineOp::LogicalXor { other }
            | PipelineOp::BlendModule { other, .. } => {
                Arc::make_mut(other).inject_execution_context_recursive(context);
            }
            PipelineOp::CompositeModule { other, mask, .. } => {
                Arc::make_mut(other).inject_execution_context_recursive(context);
                Arc::make_mut(mask).inject_execution_context_recursive(context);
            }
            PipelineOp::Paste { source, mask, .. } => {
                Arc::make_mut(source).inject_execution_context_recursive(context);
                if let Some(mask) = mask {
                    Arc::make_mut(mask).inject_execution_context_recursive(context);
                }
            }
            PipelineOp::AlphaComposite { source, .. } => {
                Arc::make_mut(source).inject_execution_context_recursive(context);
            }
            PipelineOp::Merge { bands, .. } => {
                for band in Arc::make_mut(bands).iter_mut() {
                    band.inject_execution_context_recursive(context);
                }
            }
            PipelineOp::Autocontrast {
                mask: Some(mask), ..
            }
            | PipelineOp::EqualizeMasked { mask } => {
                Arc::make_mut(mask).inject_execution_context_recursive(context);
            }
            _ => {}
        }
    }

    /// Locks this image pipeline to one compute backend.
    ///
    /// The backend choice is applied when the image is materialized. Non-pipeline
    /// images are returned unchanged because there is no deferred work to route.
    // TODO(pillow-rs#3ptb): recursive backend updates use infallible Arc/Vec
    // allocations while rebuilding shared pipeline nodes.
    // VERIFY: source=reviewed@2026-12-09; allocation=TODO; parity=pending; benchmark=pending
    pub fn use_backend(mut self, b: crate::compute::Backend) -> Image {
        self.lock_backend_recursive(b);
        self
    }

    /// Applies a caller-selected pipeline backend and architecture together.
    // TODO(pillow-rs#3ptb): this composition inherits the infallible graph
    // allocations in `use_backend` and `with_execution_context`.
    // VERIFY: source=reviewed@2027-01-02/owned-route-binding; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn with_backend_and_execution_context(
        mut self,
        backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
    ) -> Image {
        self.bind_backend_and_execution_context(backend, context);
        self
    }

    /// Applies a selected route to an owned handle without cloning its graph.
    // VERIFY: source=reviewed@2027-01-02/owned-route-binding; parity=pending; benchmark=pending
    pub(crate) fn bind_backend_and_execution_context(
        &mut self,
        backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
    ) {
        if self.is_materialized() {
            return;
        }
        if let Some(backend) = backend {
            self.lock_backend_recursive(backend);
        }
        self.bind_execution_context(context);
    }

    // TODO(pillow-rs#3ptb): Arc copy-on-write, operation vectors, pipeline
    // reconstruction, and materialization-cache creation are infallible here.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    fn lock_backend_recursive(&mut self, b: crate::compute::Backend) {
        // An identical recursive pin is already applied to nested operands;
        // keep their valid materialized results and prefix caches.
        if self.backend() == Some(b) {
            return;
        }
        let Image::Pipeline {
            source,
            ops,
            backend,
            materialized,
            ..
        } = self
        else {
            return;
        };

        Arc::make_mut(source).lock_backend_recursive(b);
        let mut flattened_ops = ops.to_vec();
        let operation_origins = if ops.has_operation_origins() {
            ops.operation_origins().to_vec()
        } else {
            Default::default()
        };
        let execution_context = ops.execution_context();
        for op in &mut flattened_ops {
            Self::lock_op_backend_recursive(op, b);
        }
        let preserves_palette = ops.preserves_palette();
        let source_format_suppressed = ops.source_format_suppressed();
        let source_info_suppressed = ops.source_info_suppressed();
        let mut rebuilt_ops = PipelineOps::from_vec_with_origins(flattened_ops, operation_origins)
            .with_palette_preservation(preserves_palette);
        // Keep the injected CPU architecture available to CPU-owned work if
        // this backend pin later selects a GPU route with CPU fallbacks.
        if let Some(context) = execution_context {
            rebuilt_ops = rebuilt_ops.with_execution_context(context);
        }
        if source_format_suppressed {
            rebuilt_ops.suppress_source_format();
        }
        if source_info_suppressed {
            rebuilt_ops.suppress_source_info();
        }
        *ops = rebuilt_ops;
        *backend = Some(b);
        // A previously inspected/materialized pipeline must execute again
        // under the newly forced backend, including nested pipeline nodes.
        *materialized = materialization_cache();
    }

    // TODO(pillow-rs#3ptb): Arc copy-on-write may clone nested graph nodes.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    pub(super) fn lock_op_backend_recursive(op: &mut PipelineOp, b: crate::compute::Backend) {
        match op {
            PipelineOp::Add { other, .. }
            | PipelineOp::Subtract { other, .. }
            | PipelineOp::Multiply { other }
            | PipelineOp::Screen { other }
            | PipelineOp::Darker { other }
            | PipelineOp::Lighter { other }
            | PipelineOp::Difference { other }
            | PipelineOp::Overlay { other }
            | PipelineOp::HardLight { other }
            | PipelineOp::SoftLight { other }
            | PipelineOp::AddModulo { other }
            | PipelineOp::SubtractModulo { other }
            | PipelineOp::LogicalAnd { other }
            | PipelineOp::LogicalOr { other }
            | PipelineOp::LogicalXor { other }
            | PipelineOp::BlendModule { other, .. } => {
                Arc::make_mut(other).lock_backend_recursive(b);
            }
            PipelineOp::CompositeModule { other, mask, .. } => {
                Arc::make_mut(other).lock_backend_recursive(b);
                Arc::make_mut(mask).lock_backend_recursive(b);
            }
            PipelineOp::Paste { source, mask, .. } => {
                Arc::make_mut(source).lock_backend_recursive(b);
                if let Some(mask) = mask {
                    Arc::make_mut(mask).lock_backend_recursive(b);
                }
            }
            PipelineOp::AlphaComposite { source, .. } => {
                Arc::make_mut(source).lock_backend_recursive(b);
            }
            PipelineOp::Merge { bands, .. } => {
                for band in Arc::make_mut(bands).iter_mut() {
                    band.lock_backend_recursive(b);
                }
            }
            PipelineOp::Autocontrast {
                mask: Some(mask), ..
            }
            | PipelineOp::EqualizeMasked { mask } => {
                Arc::make_mut(mask).lock_backend_recursive(b);
            }
            _ => {}
        }
    }

    /// Returns the backend explicitly locked on this pipeline, if any.
    pub fn backend(&self) -> Option<crate::compute::Backend> {
        match self {
            Image::Pipeline { backend, .. } => *backend,
            _ => None,
        }
    }

    /// Resolves one CPU-owned operation's requested backend and CPU architecture.
    ///
    /// An image-pinned GPU request falls back to CPU Default. For an unpinned
    /// operation, an active SIMD compatibility request supplies the CPU
    /// architecture when GPU is preferred but has no operation strategy.
    // TODO(pillow-rs#3ptb): Stage 7 must verify backend, architecture, selected
    // strategy, and fallback receipts for direct eager routes across the
    // frozen CPU mode/architecture matrix. Include the order-sensitive case
    // where use_backend follows an injected architecture context; composed
    // wrappers must re-inject their captured context after relocking. This
    // source audit is not runtime evidence.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn cpu_arch_execution_route(
        &self,
    ) -> Result<
        (
            Option<crate::compute::Backend>,
            crate::compute::ExecutionContext,
        ),
        PilError,
    > {
        let (requested_backend, _, context) = self.cpu_arch_execution_route_with_policy()?;
        Ok((requested_backend, context))
    }

    /// Captures the CPU architecture policy for a composed child operation.
    ///
    /// Host adapters use this only after Pillow's wrapper validation reaches
    /// the first public child call. Passing the result into that call keeps
    /// nested work on the parent's selected architecture.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn capture_cpu_execution_context(
        &self,
    ) -> Result<crate::compute::ExecutionContext, PilError> {
        self.cpu_arch_execution_route().map(|(_, context)| context)
    }

    /// Captures the requested CPU backend and architecture for a composed call.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn capture_cpu_execution_route(
        &self,
    ) -> Result<
        (
            Option<crate::compute::Backend>,
            crate::compute::ExecutionContext,
        ),
        PilError,
    > {
        self.cpu_arch_execution_route()
    }

    /// Resolves one CPU-owned operation's route and whether its backend is an
    /// explicit request rather than an automatic preference.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn cpu_arch_execution_route_with_policy(
        &self,
    ) -> Result<
        (
            Option<crate::compute::Backend>,
            bool,
            crate::compute::ExecutionContext,
        ),
        PilError,
    > {
        use crate::compute::Backend;

        let (requested_backend, strict_request, active_backends) = self.backend_request_policy()?;
        let context_backend = match (self.backend(), requested_backend) {
            (None, Some(Backend::Gpu)) => {
                if active_backends
                    .as_ref()
                    .is_some_and(|backends| backends.contains(&Backend::Simd))
                {
                    Backend::Simd
                } else {
                    Backend::Cpu
                }
            }
            (_, Some(Backend::Simd)) => Backend::Simd,
            _ => Backend::Cpu,
        };
        let context = self.injected_cpu_execution_context().unwrap_or_else(|| {
            crate::compute::ExecutionContext::for_routed_backend(context_backend)
        });
        Ok((requested_backend, strict_request, context))
    }

    /// Resolves the requested backend without choosing a CPU architecture.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn requested_backend_route(
        &self,
    ) -> Result<Option<crate::compute::Backend>, PilError> {
        self.backend_request_policy()
            .map(|(requested_backend, _, _)| requested_backend)
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn backend_request_policy(
        &self,
    ) -> Result<
        (
            Option<crate::compute::Backend>,
            bool,
            Option<Vec<crate::compute::Backend>>,
        ),
        PilError,
    > {
        let pinned_backend = self.backend();
        let active_backends = if pinned_backend.is_none() {
            Some(crate::compute::active_backends()?)
        } else {
            None
        };
        let requested_backend = pinned_backend.or_else(|| {
            active_backends
                .as_ref()
                .and_then(|backends| backends.first().copied())
        });
        let strict_request = pinned_backend.is_some()
            || active_backends
                .as_ref()
                .is_some_and(|backends| backends.len() == 1);
        Ok((requested_backend, strict_request, active_backends))
    }

    /// Resolves a CPU operation route without changing its error boundary.
    ///
    /// Direct host operations that historically ignored backend-state errors
    /// retain an injected context when present, and otherwise use CPU Default
    /// when routing policy cannot be inspected.
    // TODO(pillow-rs#3ptb): add a target-only fault contract for policy lookup
    // failure with an injected non-Default CPU architecture.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn cpu_arch_execution_route_advisory(
        &self,
    ) -> (
        Option<crate::compute::Backend>,
        crate::compute::ExecutionContext,
    ) {
        let (requested_backend, _, context) = self.cpu_arch_execution_route_advisory_with_policy();
        (requested_backend, context)
    }

    /// Captures the route without moving its existing advisory error boundary.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    pub(crate) fn cpu_execution_route_advisory(&self) -> crate::compute::CpuExecutionRoute {
        let (requested_backend, context) = self.cpu_arch_execution_route_advisory();
        crate::compute::CpuExecutionRoute::new(requested_backend, context)
    }

    /// Advisory CPU route that also retains whether the route is explicitly
    /// pinned or is the only active backend.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn cpu_arch_execution_route_advisory_with_policy(
        &self,
    ) -> (
        Option<crate::compute::Backend>,
        bool,
        crate::compute::ExecutionContext,
    ) {
        self.cpu_arch_execution_route_with_policy()
            .unwrap_or_else(|_| {
                let context = self.injected_cpu_execution_context().unwrap_or_else(|| {
                    crate::compute::ExecutionContext::for_routed_backend(
                        crate::compute::Backend::Cpu,
                    )
                });
                (None, false, context)
            })
    }
}

impl Image {
    /// Try applying ImageOps.grayscale immediately for the bounded native-RGB
    /// CPU/SIMD path. Other inputs keep the ordinary lazy pipeline semantics;
    /// a GPU request retains this route's CPU context for any later fallback.
    // TODO(pillow-rs#3ptb): ImageInfo and EXIF clones remain infallible; ICC
    // profile bytes now share their existing Arc.
    // TODO(pillow-rs#brg0): add a direct-Rust GPU-to-CPU Grayscale case that
    // asserts output and the injected architecture/fallback receipt.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn try_grayscale_eager_rgb(&self) -> Result<Option<Image>, PilError> {
        let Image::Loaded(data) = self else {
            return Ok(None);
        };
        let logical_mode = data.image.mode();
        if logical_mode != crate::raster::Mode::ImageRgb8 {
            return Ok(None);
        }

        let image = self.materialized_shared()?;
        if !matches!(image.as_ref(), DynamicImage::ImageRgb8(_)) {
            return Ok(None);
        }
        let dims =
            crate::checked_dims::CheckedDims::new_allow_empty(image.width(), image.height(), 3)?;
        let pixels = dims.total_pixels();
        if pixels == 0 || pixels > 256 || image.as_bytes().len() != dims.total_bytes() {
            return Ok(None);
        }

        let (requested_backend, context) = self.cpu_arch_execution_route()?;
        let Some(backend) = requested_backend else {
            return Ok(None);
        };
        let operation = PipelineOp::Grayscale;
        let inputs = crate::compute::registry::support::OperationInputs {
            image: image.as_ref(),
            palette: crate::compute::registry::support::PaletteInput {
                rgb: data.palette.as_deref(),
                alpha: data.palette_alpha.as_deref().unwrap_or_default(),
                data: data.palette_data.as_ref(),
            },
        };
        let grayscale = match backend {
            crate::compute::Backend::Cpu | crate::compute::Backend::Simd => {
                crate::compute::execute_eager_cpu_arch_image_operation_with_context(
                    "Grayscale",
                    image.as_ref(),
                    context,
                    requested_backend,
                    None,
                    |ctx| {
                        let prepared =
                            crate::compute::registry::prepare_cpu(&operation, inputs, ctx)?;
                        let selection = *prepared.selection();
                        prepared.execute().map(|output| (output, selection))
                    },
                )?
            }
            crate::compute::Backend::Gpu => {
                let output = Image::push_op(self, operation).with_execution_context(context);
                return Ok(Some(output));
            }
        };

        let mut result = Image::from_dynamic(grayscale);
        if let Image::Loaded(data) = &mut result {
            data.info = self.image_info();
            data.exif = self.exif_metadata();
            data.compatibility_icc_profile = self.compatibility_icc_profile_shared();
        }
        Ok(Some(result))
    }
}

/// GPU result provenance without retaining the input graph or its pixel owners.
#[cfg(feature = "gpu")]
#[derive(Clone)]
pub(crate) struct GpuResultMetadata {
    info: Option<ImageInfo>,
    exif: Option<Vec<u8>>,
    compatibility_icc_profile: Option<Arc<[u8]>>,
    format: Option<ImageFormat>,
}

#[cfg(feature = "gpu")]
impl GpuResultMetadata {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
    pub(crate) fn materialize(&self, image: DynamicImage, mode: &str) -> Result<Image, PilError> {
        let mut result =
            Image::from_dynamic_with_mode(image, super::mode_boundary::parse_pillow_mode(mode))?;
        if let Image::Loaded(data) = &mut result {
            data.info = self.info.clone();
            data.exif = self.exif.clone();
            data.compatibility_icc_profile = self.compatibility_icc_profile.clone();
            data.source_format = self.format;
        }
        Ok(result)
    }
}

#[cfg(feature = "gpu")]
pub(crate) struct GpuPendingGraph<'a> {
    pub(crate) source: &'a Image,
    pub(crate) cached: Option<Arc<DynamicImage>>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) mode: String,
    pub(crate) encoded_bytes: u64,
    pub(crate) ops: Vec<&'a PipelineOp>,
}

#[cfg(feature = "gpu")]
fn gpu_info_bytes(info: &ImageInfo) -> u64 {
    let profile_bytes = |profile: &image_slash_star::RawIccProfile| {
        (profile.keyword.len() + profile.data.len()) as u64
    };
    4096 + info
        .palette
        .as_ref()
        .map_or(0, |p| (p.rgb.len() + p.alpha.len()) as u64)
        + info.source_color.icc_profile().map_or(0, profile_bytes)
        + info
            .source
            .avif_item_icc_profiles()
            .iter()
            .map(|p| profile_bytes(p.profile()))
            .sum::<u64>()
        + std::mem::size_of_val(info.source.avif_item_locations()) as u64
        + std::mem::size_of_val(info.source.avif_item_properties()) as u64
        + std::mem::size_of_val(info.source.avif_item_plane_properties()) as u64
        + std::mem::size_of_val(info.source.avif_item_codec_properties()) as u64
        + std::mem::size_of_val(info.source.avif_item_relationships()) as u64
        + std::mem::size_of_val(info.source.avif_auxiliary_relationships()) as u64
        + std::mem::size_of_val(info.source.avif_premultiplied_relationships()) as u64
        + std::mem::size_of_val(info.source.avif_item_color_properties()) as u64
        + std::mem::size_of_val(info.source.avif_grid_item_ids()) as u64
}

impl Image {
    /// Inspect the primary graph without decoding or executing an image operation.
    #[cfg(feature = "gpu")]
    pub(crate) fn gpu_pending_graph(&self) -> Result<GpuPendingGraph<'_>, PilError> {
        self.gpu_pending_graph_depth(0)
    }

    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[cfg(feature = "gpu")]
    fn gpu_pending_graph_depth(&self, depth: usize) -> Result<GpuPendingGraph<'_>, PilError> {
        if depth > 64 {
            return Err(PilError::ValueError(
                "GPU graph exceeds 64 source levels".into(),
            ));
        }
        match self {
            Self::Pipeline {
                source,
                ops,
                materialized,
                backend,
                palette,
                mode,
                ..
            } => self.gpu_pending_pipeline_graph_depth(
                source,
                ops,
                materialized,
                *backend,
                palette.is_some(),
                mode,
                depth,
            ),
            Self::Loaded(data) => Ok(GpuPendingGraph {
                source: self,
                cached: Some(data.image.clone()),
                width: data.image.width(),
                height: data.image.height(),
                mode: gpu_dynamic_mode_name(&data.image)?,
                encoded_bytes: 0,
                ops: Vec::new(),
            }),
            Self::Bytes {
                source,
                info: Some(info),
                header_mode,
                materialized,
                ..
            } => Ok(GpuPendingGraph {
                source: self,
                cached: materialized.get().cloned().transpose()?,
                width: info.width,
                height: info.height,
                mode: (*header_mode)
                    .pillow_name()
                    .unwrap_or_else(|| {
                        super::codec_adapter::pillow_spelling_from_codec_image_mode(info.mode)
                    })
                    .to_owned(),
                encoded_bytes: source.bytes().len() as u64,
                ops: Vec::new(),
            }),
            _ => Err(PilError::ValueError(
                "GPU source has no proven native byte header/layout".into(),
            )),
        }
    }

    #[cfg(feature = "gpu")]
    fn gpu_pending_pipeline_graph_depth<'a>(
        &'a self,
        source: &'a Arc<Image>,
        ops: &'a PipelineOps,
        materialized: &'a MaterializationCache,
        backend: Option<crate::Backend>,
        has_palette: bool,
        mode: &'a PipelineModeCache,
        depth: usize,
    ) -> Result<GpuPendingGraph<'a>, PilError> {
        if backend.is_some_and(|backend| backend != crate::Backend::Gpu) {
            return Err(PilError::ValueError(
                "GPU batch graph is locked to another backend".into(),
            ));
        }
        let output_mode = cached_pipeline_mode(mode);
        let declared_mode = declared_pipeline_mode(mode);
        if has_palette
            || matches!(
                declared_mode,
                Some(Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
            )
        {
            return Err(PilError::ValueError(
                "GPU graph palette boundary is not yet represented by a native plan".into(),
            ));
        }
        if let Some(pixels) = materialized.get() {
            let pixels = pixels.clone()?;
            let cached_mode = declared_mode
                .or(output_mode)
                .and_then(super::mode_boundary::pillow_mode_name)
                .map(str::to_owned);
            let pixel_mode = match cached_mode {
                Some(mode) => mode,
                None => gpu_dynamic_mode_name(&pixels)?,
            };
            return Ok(self.gpu_cached_pending_graph(pixels, pixel_mode));
        }
        let (mut graph, skip) = if let Some(prefix) = ops.prefix_cache()
            && let Some(pixels) = prefix.materialized.get()
        {
            let pixels = pixels.clone()?;
            let pixel_mode = match declared_mode.and_then(super::mode_boundary::pillow_mode_name) {
                Some(mode) => mode.to_owned(),
                None => gpu_dynamic_mode_name(&pixels)?,
            };
            (
                self.gpu_cached_pending_graph(pixels, pixel_mode),
                prefix.ops_len,
            )
        } else {
            (source.gpu_pending_graph_depth(depth + 1)?, 0)
        };
        if graph
            .ops
            .len()
            .saturating_add(ops.len().saturating_sub(skip))
            > 256
        {
            return Err(PilError::ValueError(
                "GPU batch graph exceeds 256 pending operations".into(),
            ));
        }
        graph.ops.extend(ops.as_slice()[skip..].iter());
        Ok(graph)
    }

    #[cfg(feature = "gpu")]
    fn gpu_cached_pending_graph(
        &self,
        pixels: Arc<DynamicImage>,
        mode: String,
    ) -> GpuPendingGraph<'_> {
        GpuPendingGraph {
            source: self,
            width: pixels.width(),
            height: pixels.height(),
            mode,
            cached: Some(pixels),
            encoded_bytes: 0,
            ops: Vec::new(),
        }
    }

    /// Conservative metadata ownership reservation, without cloning payloads.
    #[cfg(feature = "gpu")]
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
    pub(crate) fn gpu_metadata_bytes(&self) -> u64 {
        let icc_bytes = self
            .compatibility_icc_profile()
            .map_or(0, |profile| profile.len() as u64);
        let mut leaf = self;
        while let Self::Pipeline { source, .. } = leaf {
            leaf = source;
        }
        let (info, exif) = match leaf {
            Self::Pipeline { .. } => unreachable!(),
            Self::Loaded(data) => (data.info.as_ref(), data.exif.as_ref()),
            Self::Paletted(data) => (data.info.as_ref(), data.exif.as_ref()),
            Self::Bytes { source, info, .. } => {
                return (source.bytes().len() as u64)
                    .saturating_mul(16)
                    .saturating_add(info.as_ref().map_or(0, gpu_info_bytes))
                    .saturating_add(icc_bytes);
            }
        };
        4096 + exif.map_or(0, |bytes| bytes.len() as u64)
            + info.map_or(0, gpu_info_bytes)
            + icc_bytes
    }

    /// Publish pixels produced externally, retaining the normal pipeline metadata.
    #[cfg(feature = "gpu")]
    // TODO(pillow-rs#3ptb): ImageInfo and EXIF clones remain infallible; ICC
    // profile bytes now share their existing Arc.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=n/a
    pub(crate) fn gpu_result_metadata(&self) -> GpuResultMetadata {
        GpuResultMetadata {
            info: self.image_info(),
            exif: self.exif_metadata(),
            compatibility_icc_profile: self.compatibility_icc_profile_shared(),
            format: match self {
                Self::Pipeline { format, .. } | Self::Bytes { format, .. } => *format,
                Self::Loaded(source) => source.source_format,
                Self::Paletted(source) => source.source_format,
            },
        }
    }

    /// Return whether two cloned handles refer to the same immutable source
    /// node for execution-resource reuse.
    ///
    /// Public wrappers intentionally create a fresh `Arc<Image>` for each
    /// operation argument, so comparing those outer handles would miss the
    /// fact that the underlying loaded pixels or lazy materialization cache is
    /// shared. This identity is narrower than pixel equality: independently
    /// created images with equal bytes must not be treated as one secondary.
    pub(crate) fn shares_execution_source(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Loaded(left), Self::Loaded(right)) => Arc::ptr_eq(&left.image, &right.image),
            (Self::Paletted(left), Self::Paletted(right)) => {
                Arc::ptr_eq(&left.materialized, &right.materialized)
            }
            (
                Self::Bytes {
                    materialized: left, ..
                },
                Self::Bytes {
                    materialized: right,
                    ..
                },
            )
            | (
                Self::Pipeline {
                    materialized: left, ..
                },
                Self::Pipeline {
                    materialized: right,
                    ..
                },
            ) => Arc::ptr_eq(left, right),
            _ => false,
        }
    }
}

/// Preserves the input image color type after operations that may widen to RGBA.
///
/// For L/LA modes, extracts the R channel directly (GPU stores luma in R, and
/// G/B may be stale after mode-aware processing). Uses `to_luma8()`/`to_luma_alpha8()`
/// only as a fallback.
#[cfg(feature = "gpu")]
pub fn preserve_mode(original: &DynamicImage, result: DynamicImage) -> DynamicImage {
    let orig_color = original.color();
    let res_color = result.color();
    if orig_color == res_color {
        return result;
    }
    match orig_color {
        crate::raster::ColorType::L8 => {
            // Extract R channel directly — GPU mode-aware shaders only update R for L mode.
            // G and B may be stale; to_luma8() weights all three channels and would be wrong.
            let rgba = result.to_rgba8();
            let (w, h) = rgba.dimensions();
            let luma: Vec<u8> = rgba.pixels().map(|px| px[0]).collect();
            DynamicImage::ImageLuma8(
                crate::raster::GrayImage::from_raw(w, h, luma).unwrap_or_else(|| result.to_luma8()),
            )
        }
        crate::raster::ColorType::La8 => {
            // Extract R (luma) and A (alpha) directly.
            let rgba = result.to_rgba8();
            let (w, h) = rgba.dimensions();
            let la: Vec<u8> = rgba.pixels().flat_map(|px| [px[0], px[3]]).collect();
            DynamicImage::ImageLumaA8(
                crate::raster::GrayAlphaImage::from_raw(w, h, la)
                    .unwrap_or_else(|| result.to_luma_alpha8()),
            )
        }
        crate::raster::ColorType::Rgb8 => DynamicImage::ImageRgb8(result.to_rgb8()),
        crate::raster::ColorType::Rgba8 => DynamicImage::ImageRgba8(result.to_rgba8()),
        _ => result,
    }
}
