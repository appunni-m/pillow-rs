//! Lazy pipeline state, metadata inference, and construction methods for [`Image`].

use std::sync::{Arc, OnceLock};

use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

use super::{Image, PaletteData};

mod dimensions;
pub(super) use dimensions::known_pipeline_op_dimensions;
mod mode;
#[cfg(feature = "gpu")]
pub(crate) use mode::known_pipeline_op_mode;
pub(crate) use mode::known_pipeline_op_mode_with_expansion;
use mode::op_preserves_mode;

/// Persistent operation list used by lazy image nodes.
///
/// Appending to an existing `Image::Pipeline` keeps an immutable parent link
/// instead of cloning the complete operation vector. The first execution of a
/// node flattens the chain once and shares that immutable slice with every
/// subsequent route, metadata query, or backend execution. This keeps graph
/// construction linear for long lazy chains while preserving the existing
/// slice-based backend contract at the execution boundary.
#[derive(Debug, Clone)]
pub struct PipelineOps {
    chain: Arc<PipelineOpChain>,
    prefix_cache: Option<PipelinePrefixCache>,
    palette_output: Arc<OnceLock<PipelinePaletteOutput>>,
    source_format_suppressed: bool,
    source_info_suppressed: bool,
    preserves_palette: bool,
    execution_context: Option<crate::compute::ExecutionContext>,
}

/// Palette data and wrapper policy produced by a materialized P/PA Convert.
///
/// Palette conversion is data-dependent, so its generated palette cannot be
/// attached when the lazy operation is queued. Keep it beside the operation
/// graph and publish it only after the matching raster has materialized.
#[derive(Debug, Clone)]
pub(crate) struct PipelinePaletteOutput {
    pub(crate) mode: Mode,
    pub(crate) palette: Option<Vec<u8>>,
    pub(crate) palette_alpha: Option<Vec<u8>>,
    pub(crate) palette_data: Option<super::PaletteData>,
    pub(crate) wrapper_metadata: crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata,
}

#[derive(Debug)]
struct PipelineOpChain {
    parent: Option<Arc<PipelineOpChain>>,
    op: Option<PipelineOp>,
    origin: Option<crate::PipelineTelemetryOrigin>,
    len: usize,
    mode_preserving: bool,
    flattened: OnceLock<Arc<[PipelineOp]>>,
    flattened_origins: OnceLock<Arc<[Option<crate::PipelineTelemetryOrigin>]>>,
}

impl PipelineOps {
    // TODO(pillow-rs#3ptb): this infallible graph constructor allocates two
    // Arc control blocks; propagate allocation failure if the API gains a
    // fallible pipeline-construction boundary.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn empty() -> Self {
        Self {
            chain: Arc::new(PipelineOpChain {
                parent: None,
                op: None,
                origin: None,
                len: 0,
                mode_preserving: true,
                flattened: OnceLock::new(),
                flattened_origins: OnceLock::new(),
            }),
            prefix_cache: None,
            palette_output: Arc::new(OnceLock::new()),
            source_format_suppressed: false,
            source_info_suppressed: false,
            preserves_palette: false,
            execution_context: None,
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=n/a
    pub(crate) fn is_empty(&self) -> bool {
        self.chain.len == 0
    }

    pub(crate) fn one(op: PipelineOp) -> Self {
        let origin = Self::capture_origin();
        Self::one_with_origin(op, origin)
    }

    // TODO(pillow-rs#3ptb): operation-chain and palette-cache Arc allocation
    // cannot report MemoryError through this infallible constructor.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    fn one_with_origin(op: PipelineOp, origin: Option<crate::PipelineTelemetryOrigin>) -> Self {
        let mode_preserving = op_preserves_mode(&op);
        Self {
            chain: Arc::new(PipelineOpChain {
                parent: None,
                op: Some(op),
                origin,
                len: 1,
                mode_preserving,
                flattened: OnceLock::new(),
                flattened_origins: OnceLock::new(),
            }),
            prefix_cache: None,
            palette_output: Arc::new(OnceLock::new()),
            source_format_suppressed: false,
            source_info_suppressed: false,
            preserves_palette: false,
            execution_context: None,
        }
    }

    pub(crate) fn append(&self, op: PipelineOp) -> Self {
        let origin = Self::capture_origin();
        self.append_with_origin(op, origin)
    }

    // TODO(pillow-rs#3ptb): appending a chain node and creating its palette
    // cache use infallible Arc allocation; propagate failures through a
    // fallible graph-construction boundary.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    fn append_with_origin(
        &self,
        op: PipelineOp,
        origin: Option<crate::PipelineTelemetryOrigin>,
    ) -> Self {
        Self {
            chain: Arc::new(PipelineOpChain {
                parent: Some(Arc::clone(&self.chain)),
                origin,
                mode_preserving: self.chain.mode_preserving && op_preserves_mode(&op),
                op: Some(op),
                len: self.chain.len + 1,
                flattened: OnceLock::new(),
                flattened_origins: OnceLock::new(),
            }),
            prefix_cache: self.prefix_cache.clone(),
            palette_output: Arc::new(OnceLock::new()),
            // Appending a node must not restore source provenance after `copy`.
            // TODO(pillow-rs#3ptb): parity-check copy followed by a lazy
            // palette-producing operation against source_format metadata.
            source_format_suppressed: self.source_format_suppressed,
            source_info_suppressed: self.source_info_suppressed,
            preserves_palette: false,
            execution_context: self.execution_context,
        }
    }

    pub(crate) fn from_vec_with_origins(
        ops: Vec<PipelineOp>,
        origins: Vec<Option<crate::PipelineTelemetryOrigin>>,
    ) -> Self {
        ops.into_iter()
            .zip(origins.into_iter().chain(std::iter::repeat(None)))
            .fold(Self::empty(), |pipeline, (op, origin)| {
                pipeline.append_with_origin(op, origin)
            })
    }

    // TODO(pillow-rs#3ptb): make lazy operation flattening report allocation
    // failure; the current borrowed-slice API and OnceLock cannot return it.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn as_slice(&self) -> &[PipelineOp] {
        self.chain
            .flattened
            .get_or_init(|| {
                let mut reversed = Vec::with_capacity(self.chain.len);
                let mut cursor = Some(Arc::clone(&self.chain));
                while let Some(node) = cursor {
                    if let Some(op) = node.op.as_ref() {
                        reversed.push(op.clone());
                    }
                    cursor = node.parent.as_ref().map(Arc::clone);
                }
                reversed.reverse();
                Arc::<[PipelineOp]>::from(reversed)
            })
            .as_ref()
    }

    // TODO(pillow-rs#3ptb): make telemetry-origin flattening report allocation
    // failure; the current borrowed-slice API and OnceLock cannot return it.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn operation_origins(&self) -> &[Option<crate::PipelineTelemetryOrigin>] {
        self.chain
            .flattened_origins
            .get_or_init(|| {
                let mut reversed = Vec::with_capacity(self.chain.len);
                let mut cursor = Some(Arc::clone(&self.chain));
                while let Some(node) = cursor {
                    if node.op.is_some() {
                        reversed.push(node.origin.clone());
                    }
                    cursor = node.parent.as_ref().map(Arc::clone);
                }
                reversed.reverse();
                Arc::<[Option<crate::PipelineTelemetryOrigin>]>::from(reversed)
            })
            .as_ref()
    }

    pub(crate) fn has_operation_origins(&self) -> bool {
        let mut cursor = Some(Arc::clone(&self.chain));
        while let Some(node) = cursor {
            if node.origin.is_some() {
                return true;
            }
            cursor = node.parent.as_ref().map(Arc::clone);
        }
        false
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn telemetry_origin_scope(
        &self,
    ) -> Option<crate::compute::RestorePipelineOperationOrigins> {
        if !crate::compute::Backend::pipeline_telemetry_enabled() {
            return None;
        }
        Some(crate::compute::enter_operation_origins(
            self.as_slice()
                .iter()
                .zip(self.operation_origins())
                .map(|(op, origin)| (crate::compute::registry::variant_key(op), origin.clone())),
        ))
    }

    fn capture_origin() -> Option<crate::PipelineTelemetryOrigin> {
        crate::compute::Backend::pipeline_telemetry_enabled()
            .then(crate::compute::capture_active_origin)
            .flatten()
    }

    pub(crate) fn to_vec(&self) -> Vec<PipelineOp> {
        self.as_slice().to_vec()
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn mode_preserving(&self) -> bool {
        self.chain.mode_preserving
    }

    pub(crate) fn len(&self) -> usize {
        self.chain.len
    }

    pub(crate) fn prefix_cache(&self) -> Option<&PipelinePrefixCache> {
        self.prefix_cache.as_ref()
    }

    /// Returns a CPU execution context injected by a composed image operation.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn execution_context(&self) -> Option<crate::compute::ExecutionContext> {
        self.execution_context
    }

    /// Binds all operations in this pipeline node to the caller's selected CPU context.
    ///
    /// Context changes invalidate any prefix pixels and palette output produced
    /// under a different architecture.
    // TODO(pillow-rs#3ptb): resetting this shared cache creates an infallible
    // Arc control block; propagate failure when context binding can return it.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn with_execution_context(
        mut self,
        execution_context: crate::compute::ExecutionContext,
    ) -> Self {
        if self.execution_context != Some(execution_context) {
            self.prefix_cache = None;
            self.palette_output = Arc::new(OnceLock::new());
            self.execution_context = Some(execution_context);
        }
        self
    }

    fn with_prefix_cache(mut self, prefix_cache: Option<PipelinePrefixCache>) -> Self {
        self.prefix_cache = prefix_cache;
        self
    }

    /// Returns palette and wrapper data after this node has materialized.
    pub(crate) fn palette_output(&self) -> Option<&PipelinePaletteOutput> {
        self.palette_output.get()
    }

    /// Publishes generated palette metadata after output validation succeeds.
    pub(crate) fn cache_palette_output(
        &self,
        output: PipelinePaletteOutput,
    ) -> Result<(), PilError> {
        self.palette_output.set(output).map_err(|_| {
            PilError::InternalError("pipeline palette output was initialized twice".to_owned())
        })
    }

    /// Marks a copied node whose public `format` value was cleared.
    pub(crate) fn suppress_source_format(&mut self) {
        self.source_format_suppressed = true;
    }

    /// Returns whether copy semantics suppress a preserved source format.
    pub(crate) fn source_format_suppressed(&self) -> bool {
        self.source_format_suppressed
    }

    /// Marks an allocated canvas whose source Image.info provenance is dropped.
    pub(crate) fn suppress_source_info(&mut self) {
        self.source_info_suppressed = true;
    }

    /// Returns whether an operation replaced the source metadata with a new
    /// canvas and therefore does not inherit Image.info or EXIF data.
    pub(crate) fn source_info_suppressed(&self) -> bool {
        self.source_info_suppressed
    }

    /// Records whether the output contract inherits its source palette.
    pub(crate) fn with_palette_preservation(mut self, preserves_palette: bool) -> Self {
        self.preserves_palette = preserves_palette;
        self
    }

    /// Returns whether a materialized result should publish inherited palette data.
    pub(crate) fn preserves_palette(&self) -> bool {
        self.preserves_palette
    }
}

/// Provides borrowed slice access to the flattened operation sequence.
impl std::ops::Deref for PipelineOps {
    type Target = [PipelineOp];

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=n/a
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

/// Shared once-initialized operation-ready pixel result for lazy image nodes.
pub type MaterializationCache = Arc<OnceLock<Result<Arc<DynamicImage>, PilError>>>;

/// A materialized prefix that can be shared by flattened sibling pipelines.
///
/// This cache is intentionally limited to a prefix of a mode-preserving,
/// non-palette pipeline. Palette transitions and mode-changing operations
/// retain the ordinary full-chain evaluator because their representation and
/// metadata are part of the operation boundary.
#[derive(Debug, Clone)]
pub struct PipelinePrefixCache {
    /// Number of operations represented by the cached image.
    pub(super) ops_len: usize,
    /// Shared result for the prefix node.
    pub(super) materialized: MaterializationCache,
}

/// Shared once-initialized shape metadata for a lazy pipeline node.
///
/// `None` means that the operation list is valid but contains a dimension or
/// validation transition that cannot be determined without materialization.
/// The error case is cached as well so repeated metadata queries do not repeat
/// a failing source-header lookup.
pub type PipelineShapeCache = Arc<OnceLock<Result<Option<(u32, u32)>, PilError>>>;

/// Single cached mode state for a lazy pipeline node.
///
/// A declared mode carries operation output metadata. A planned mode is
/// computed from the graph on demand; `Planned(None)` keeps the existing
/// materialization fallback for transitions that cannot be inferred.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PipelineModeState {
    /// The lazy graph carries its output identity from construction/update.
    Declared(Mode),
    /// Metadata planning inferred the output identity from the lazy graph.
    Planned(Option<Mode>),
}

/// Opaque shared cache for a lazy pipeline's declared or planned output mode.
#[derive(Debug, Clone)]
pub struct PipelineModeCache {
    state: Arc<OnceLock<Result<PipelineModeState, PilError>>>,
}

impl PipelineModeCache {
    // TODO(pillow-rs#3ptb): make the mode cache's Arc allocation fallible when
    // lazy graph construction can propagate MemoryError.
    // VERIFY: source=reviewed@2026-12-14; allocation=TODO; parity=pending; benchmark=pending
    fn new() -> Self {
        Self {
            state: Arc::new(OnceLock::new()),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn with_declared_mode(mode: Mode) -> Self {
        let cache = Self::new();
        let _ = cache.state.set(Ok(PipelineModeState::Declared(mode)));
        cache
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn get(&self) -> Option<&Result<PipelineModeState, PilError>> {
        self.state.get()
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn get_or_init<F>(&self, initialize: F) -> &Result<PipelineModeState, PilError>
    where
        F: FnOnce() -> Result<PipelineModeState, PilError>,
    {
        self.state.get_or_init(initialize)
    }
}

// TODO(pillow-rs#3ptb): make this Arc-backed cache constructor fallible and
// propagate errors through image and pipeline constructors.
// VERIFY: source=reviewed@2026-12-14; allocation=TODO; parity=pending; benchmark=pending
pub(crate) fn materialization_cache() -> MaterializationCache {
    Arc::new(OnceLock::new())
}

// TODO(pillow-rs#3ptb): make this Arc-backed cache constructor fallible and
// propagate errors through image and pipeline constructors.
// VERIFY: source=reviewed@2026-12-14; allocation=TODO; parity=pending; benchmark=pending
pub(crate) fn pipeline_shape_cache() -> PipelineShapeCache {
    Arc::new(OnceLock::new())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn pipeline_mode_cache() -> PipelineModeCache {
    PipelineModeCache::new()
}

/// Creates the single pipeline mode cache, optionally seeded with an output
/// identity already known while constructing or updating the lazy graph.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn pipeline_mode_cache_for(output_mode: Option<Mode>) -> PipelineModeCache {
    match output_mode {
        Some(mode) => PipelineModeCache::with_declared_mode(mode),
        None => pipeline_mode_cache(),
    }
}

/// Returns a mode already carried by the graph or resolved by a prior metadata
/// query, without triggering planning or materialization.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn cached_pipeline_mode(cache: &PipelineModeCache) -> Option<Mode> {
    cache
        .get()
        .and_then(|result| result.as_ref().ok())
        .and_then(|state| match state {
            PipelineModeState::Declared(mode) | PipelineModeState::Planned(Some(mode)) => {
                Some(*mode)
            }
            PipelineModeState::Planned(None) => None,
        })
}

/// Returns only the output identity carried by the graph, not one inferred by
/// a later metadata query.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn declared_pipeline_mode(cache: &PipelineModeCache) -> Option<Mode> {
    cache
        .get()
        .and_then(|result| result.as_ref().ok())
        .and_then(|state| match state {
            PipelineModeState::Declared(mode) => Some(*mode),
            PipelineModeState::Planned(_) => None,
        })
}

struct PipelineOutputMetadata {
    source_is_paletted: bool,
    palette_safe: bool,
    promotes_p_to_pa: bool,
    output_mode: Option<Mode>,
    palette: Option<Vec<u8>>,
    palette_alpha: Option<Vec<u8>>,
    palette_data: Option<PaletteData>,
    preserves_palette: bool,
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn pipeline_output_metadata(source: &Image, op: &PipelineOp) -> PipelineOutputMetadata {
    let source_is_paletted = source.has_palette_samples();
    let palette_safe = source_is_paletted
        && source
            .known_mode_identity()
            .is_some_and(|mode| Image::is_palette_safe_op_for_mode(mode, op));
    let promotes_p_to_pa = source.has_palette_mode()
        && matches!(
            op,
            PipelineOp::PutAlpha {
                mode: Mode::ImagePalette8,
                ..
            } | PipelineOp::PutAlphaData {
                mode: Mode::ImagePalette8,
                ..
            }
        );
    let output_mode = pipeline_output_mode(source, op, source_is_paletted, palette_safe);
    let (palette, palette_alpha, palette_data, preserves_palette) =
        pipeline_output_palette(source, op, palette_safe);
    PipelineOutputMetadata {
        source_is_paletted,
        palette_safe,
        promotes_p_to_pa,
        output_mode,
        palette,
        palette_alpha,
        palette_data,
        preserves_palette,
    }
}

/// Applies the source pipeline's route to image operands on one queued op.
// TODO(pillow-rs#3ptb): add nested lazy-operand selection/fallback receipts
// and verify cache reuse when the inherited route is already identical.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn inherit_operation_route(source: &Image, op: &mut PipelineOp) {
    if let Some(backend) = source.backend() {
        Image::lock_op_backend_recursive(op, backend);
    }
    if let Some(context) = source.injected_execution_context() {
        Image::inject_op_execution_context_recursive(op, context);
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=passed@2026-12-02; benchmark=pending
fn generated_pipeline_icc_profile(source: &Image, op: &PipelineOp) -> Option<Arc<[u8]>> {
    match op {
        PipelineOp::ConvertLab { icc_profile } => Some(Arc::clone(icc_profile)),
        PipelineOp::Convert {
            mode: Mode::ImageLab8,
            matrix: None,
            ..
        } if matches!(
            source.known_mode_identity(),
            Some(Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
        ) =>
        {
            Some(crate::lab::identity_profile().into())
        }
        PipelineOp::Convert {
            mode: Mode::ImageRgb8 | Mode::ImageRgba8 | Mode::ImageRgbx8,
            matrix: None,
            ..
        } if source.known_mode_identity() == Some(Mode::ImageLab8) => {
            Some(crate::lab::output_srgb_profile().into())
        }
        _ => source.compatibility_icc_profile_shared(),
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn new_pipeline_node(
    source: Arc<Image>,
    ops: PipelineOps,
    backend: Option<crate::compute::Backend>,
    output_mode: Option<Mode>,
    palette: Option<Vec<u8>>,
    palette_alpha: Option<Vec<u8>>,
    palette_data: Option<PaletteData>,
    preserves_palette: bool,
) -> Image {
    // Carry an injected route across nodes that split a logical operation at
    // a mode boundary, preferring the context already attached to the ops.
    let execution_context = ops
        .execution_context()
        .or_else(|| source.injected_execution_context());
    let image = Image::Pipeline {
        source,
        ops: ops.with_palette_preservation(preserves_palette),
        format: None,
        backend,
        palette,
        palette_alpha,
        palette_data,
        compatibility_icc_profile: None,
        materialized: materialization_cache(),
        shape: pipeline_shape_cache(),
        mode: pipeline_mode_cache_for(output_mode),
    };
    match execution_context {
        Some(context) => image.with_execution_context(context),
        None => image,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn append_pipeline_op(
    source: &Arc<Image>,
    ops: &PipelineOps,
    backend: Option<crate::compute::Backend>,
    materialized: &MaterializationCache,
    op: PipelineOp,
    source_is_paletted: bool,
    output_mode: Option<Mode>,
    palette: Option<Vec<u8>>,
    palette_alpha: Option<Vec<u8>>,
    palette_data: Option<PaletteData>,
    preserves_palette: bool,
) -> Image {
    let output_matches_source_mode = match (source.known_mode_identity(), output_mode) {
        (Some(source_mode), Some(output_mode)) => source_mode == output_mode,
        _ => false,
    };
    let can_reuse_prefix = !source_is_paletted
        && !ops.is_empty()
        && ops.mode_preserving()
        && op_preserves_mode(&op)
        && output_matches_source_mode;
    let ancestor_cache = if can_reuse_prefix {
        if materialized.get().is_some() {
            Some(PipelinePrefixCache {
                ops_len: ops.len(),
                materialized: Arc::clone(materialized),
            })
        } else {
            // An unmaterialized prefix must stay part of the flattened batch.
            // Marking its empty cache here makes evaluate_pipeline split every
            // lazy chain into a prefix and suffix submission, defeating GPU
            // batching and adding an avoidable frame copy.
            ops.prefix_cache().cloned()
        }
    } else {
        None
    };
    let new_ops = ops
        .append(op)
        .with_prefix_cache(ancestor_cache)
        .with_palette_preservation(preserves_palette);
    new_pipeline_node(
        Arc::clone(source),
        new_ops,
        backend,
        output_mode,
        palette,
        palette_alpha,
        palette_data,
        preserves_palette,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn pipeline_output_mode(
    source: &Image,
    op: &PipelineOp,
    source_is_paletted: bool,
    palette_safe: bool,
) -> Option<Mode> {
    let source_mode = source.known_mode_identity();
    let output_mode = if matches!(
        op,
        PipelineOp::ExtractBand { .. }
            | PipelineOp::Merge { .. }
            | PipelineOp::PutAlpha { .. }
            | PipelineOp::PutAlphaData { .. }
    ) {
        source_mode.and_then(|mode| {
            known_pipeline_op_mode_with_expansion(op, mode, source.palette_expansion_mode(mode))
        })
    } else if source_is_paletted {
        if source_mode == Some(Mode::ImagePaletteAlpha8)
            && matches!(op, PipelineOp::PutPixel { .. })
        {
            // PA writes keep the raw index/alpha sample layout even when no
            // RGB palette is attached, so later conversion still sees PA.
            Some(Mode::ImagePaletteAlpha8)
        } else {
            palette_safe
                .then(|| match source_mode {
                    Some(Mode::ImagePaletteAlpha8) => Mode::ImagePaletteAlpha8,
                    _ => Mode::ImagePalette8,
                })
                .or_else(|| {
                    source_mode.and_then(|mode| {
                        known_pipeline_op_mode_with_expansion(
                            op,
                            mode,
                            source.palette_expansion_mode(mode),
                        )
                    })
                })
        }
    } else {
        source_mode.and_then(|mode| {
            known_pipeline_op_mode_with_expansion(op, mode, source.palette_expansion_mode(mode))
        })
    };

    // The lazy planner owns palette-dependent transitions; operation support
    // declares every static source/output identity.
    output_mode
}

// TODO(pillow-rs#3ptb): parity-check P/PA PutAlpha palette and wrapper
// metadata retention, including errors after Python promotion.
// VERIFY: source=reviewed@2027-01-02/merge-indexed-palette; parity=pending; benchmark=pending
fn pipeline_output_palette(
    source: &Image,
    op: &PipelineOp,
    palette_safe: bool,
) -> (Option<Vec<u8>>, Option<Vec<u8>>, Option<PaletteData>, bool) {
    if let Some(palette) = super::materialization::indexed_merge_palette(source, op) {
        return palette;
    }
    let palette_chop = matches!(
        op,
        PipelineOp::Add { .. }
            | PipelineOp::Subtract { .. }
            | PipelineOp::Multiply { .. }
            | PipelineOp::Screen { .. }
            | PipelineOp::Darker { .. }
            | PipelineOp::Lighter { .. }
            | PipelineOp::Difference { .. }
            | PipelineOp::Overlay { .. }
            | PipelineOp::HardLight { .. }
            | PipelineOp::SoftLight { .. }
            | PipelineOp::AddModulo { .. }
            | PipelineOp::SubtractModulo { .. }
    );
    if palette_chop
        && source.has_palette_samples()
        && matches!(
            source.known_mode_identity(),
            Some(Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
        )
    {
        // ImageChops wraps a new indexed core with Image._new. The wrapper's
        // palette object remains attached, while the core palette exposed by
        // getpalette() is empty; retain that observable empty result here.
        return (
            Some(Vec::new()),
            Some(Vec::new()),
            Some(PaletteData::Rgb),
            false,
        );
    }
    // Pillow `Image.transform` copies the source palette for both P and PA
    // results when one is attached. Transform therefore stays on the ordinary
    // palette-preserving path below while operating on native samples.
    // TODO(pillow-rs#3ptb): freeze P/PA transform sample bytes, copied palette,
    // and selected/fallback output metadata receipts in the parity matrix.
    let palette_dropped_by_pa_operation = source.known_mode_identity()
        == Some(Mode::ImagePaletteAlpha8)
        && match op {
            PipelineOp::Resize { filter, .. }
            | PipelineOp::ResizeBoxed { filter, .. }
            | PipelineOp::Thumbnail { filter, .. }
            | PipelineOp::Fit { filter, .. }
            | PipelineOp::Contain { filter, .. }
            | PipelineOp::Cover { filter, .. } => {
                !matches!(filter, crate::pipeline::ResampleFilter::Nearest)
            }
            PipelineOp::Filter3x3 { .. } | PipelineOp::Filter5x5 { .. } => true,
            // Pillow allocates a fresh PA core without a palette for a
            // non-identity reduction. Identity reductions retain the source.
            PipelineOp::Reduce { x_factor, y_factor } => *x_factor != 1 || *y_factor != 1,
            _ => false,
        };
    if palette_dropped_by_pa_operation {
        // Pillow creates an indexed result with an empty palette for this PA operation.
        return (
            Some(Vec::new()),
            Some(Vec::new()),
            Some(PaletteData::Rgb),
            true,
        );
    }
    // PutAlpha changes P pixels from one-byte indices to PA index/alpha pairs,
    // but the attached palette still resolves those indices. Keep this
    // metadata-preservation decision separate from `palette_safe`, which
    // controls whether the indexed operation can stay on the same sample
    // layout and therefore whether a mode boundary is required.
    let putalpha_preserves_indexed_palette = source.has_palette_samples()
        && matches!(
            op,
            PipelineOp::PutAlpha { .. } | PipelineOp::PutAlphaData { .. }
        );
    let preserve_palette = (palette_safe || putalpha_preserves_indexed_palette)
        && !matches!(op, PipelineOp::ExtractBand { .. })
        && !palette_dropped_by_pa_operation;
    // TODO(pillow-rs#3ptb): Image::push_op has an infallible return type, so
    // this boundary must retain the public Image::palette copy for now.
    let palette = if preserve_palette {
        source.palette()
    } else {
        None
    };
    let palette_alpha = if preserve_palette {
        source.palette_alpha()
    } else {
        None
    };
    let palette_data = if preserve_palette {
        source.has_attached_palette().then(|| {
            source.palette_data().cloned().unwrap_or_else(|| {
                PaletteData::from_alpha(palette_alpha.as_deref().unwrap_or_default())
            })
        })
    } else {
        None
    };
    (palette, palette_alpha, palette_data, preserve_palette)
}

impl Image {
    pub(crate) fn suppress_pipeline_source_info(&mut self) {
        if let Image::Pipeline { ops, .. } = self {
            ops.suppress_source_info();
        }
    }

    /// Replaces palette metadata on an already queued pipeline operation.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn set_pipeline_output_palette(
        &mut self,
        output_palette: Option<Vec<u8>>,
        output_palette_alpha: Option<Vec<u8>>,
        output_palette_data: Option<PaletteData>,
    ) {
        if let Image::Pipeline {
            palette,
            palette_alpha,
            palette_data,
            ..
        } = self
        {
            *palette = output_palette;
            *palette_alpha = output_palette_alpha;
            *palette_data = output_palette_data;
        }
    }

    // ── Pipeline ops ──

    /// Returns a lazy image with `op` appended to its pipeline.
    ///
    /// Existing pipelines are extended in order. Non-pipeline images become the
    /// source of a new pipeline. Mode metadata and palettes are carried forward
    /// when the operation can preserve them; mode-changing operations declare
    /// a replacement output identity when the contract can resolve it.
    // TODO(pillow-rs#3ptb): this infallible API also allocates source and
    // operation-chain Arc control blocks; add a fallible counterpart before
    // claiming allocation-failure coverage for lazy graph construction.
    // VERIFY: source=reviewed@2026-12-14; allocation=TODO; parity=pending; benchmark=pending
    pub fn push_op(source: &Image, op: PipelineOp) -> Image {
        let generated_icc_profile = generated_pipeline_icc_profile(source, &op);
        let PipelineOutputMetadata {
            source_is_paletted,
            palette_safe,
            promotes_p_to_pa,
            output_mode,
            palette,
            palette_alpha,
            palette_data,
            preserves_palette,
        } = pipeline_output_metadata(source, &op);
        let mut op = op;
        // Bind nested images before flattening or splitting the pipeline. A
        // same-context fast path on the new root cannot bind new operands.
        inherit_operation_route(source, &mut op);
        let palette_conversion = matches!(
            &op,
            PipelineOp::Convert {
                mode: Mode::ImagePalette8 | Mode::ImagePaletteAlpha8,
                matrix: None,
                ..
            }
        );
        let deferred_palette_conversion = matches!(
            source,
            Image::Pipeline { ops, .. }
                if ops.len() == 1
                    && matches!(
                        ops.as_slice().first(),
                        Some(PipelineOp::Convert {
                            mode: Mode::ImagePalette8 | Mode::ImagePaletteAlpha8,
                            matrix: None,
                            ..
                        })
                    )
        );
        let mut output = match source {
            // Keep a concrete sample-layout boundary around palette expansion
            // and P↔PA transitions. A flattened batch has only one external
            // mode tag, so it cannot correctly run P operations before
            // putalpha or PA operations after it (especially on the GPU).
            Image::Pipeline { .. }
                if palette_conversion
                    || (source_is_paletted
                        && (!palette_safe
                            || promotes_p_to_pa
                            || source.known_mode_identity() == Some(Mode::ImagePaletteAlpha8)
                            || deferred_palette_conversion)) =>
            {
                new_pipeline_node(
                    Arc::new(source.clone()),
                    PipelineOps::one(op),
                    source.backend(),
                    output_mode,
                    palette,
                    palette_alpha,
                    palette_data,
                    preserves_palette,
                )
            }
            Image::Pipeline {
                source: pipeline_source,
                ops,
                backend,
                materialized: pipeline_materialized,
                ..
            } => append_pipeline_op(
                pipeline_source,
                ops,
                *backend,
                pipeline_materialized,
                op,
                source_is_paletted,
                output_mode,
                palette,
                palette_alpha,
                palette_data,
                preserves_palette,
            ),
            other => new_pipeline_node(
                Arc::new(other.clone()),
                PipelineOps::one(op),
                other.backend(),
                output_mode,
                palette,
                palette_alpha,
                palette_data,
                preserves_palette,
            ),
        };
        if let Image::Pipeline {
            compatibility_icc_profile,
            ..
        } = &mut output
        {
            *compatibility_icc_profile = generated_icc_profile;
        }
        output
    }

    /// Returns a lazy one-operation pipeline with an explicit output mode.
    ///
    /// A separate node is required for mode-changing operations: flattening
    /// into an existing pipeline would pass the final mode tag to operations
    /// that execute before the mode transition.
    // TODO(pillow-rs#3ptb): this infallible API allocates a source Arc and
    // pipeline caches; propagate MemoryError through a fallible graph boundary.
    // VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn push_mode_changing_op(
        source: &Image,
        op: PipelineOp,
        output_mode: Mode,
    ) -> Image {
        let mut op = op;
        inherit_operation_route(source, &mut op);
        let image = Image::Pipeline {
            source: Arc::new(source.clone()),
            ops: PipelineOps::one(op),
            format: None,
            backend: source.backend(),
            palette: None,
            palette_alpha: None,
            palette_data: None,
            compatibility_icc_profile: None,
            materialized: materialization_cache(),
            shape: pipeline_shape_cache(),
            mode: pipeline_mode_cache_for(Some(output_mode)),
        };
        match source.injected_execution_context() {
            Some(context) => image.with_execution_context(context),
            None => image,
        }
    }
}
