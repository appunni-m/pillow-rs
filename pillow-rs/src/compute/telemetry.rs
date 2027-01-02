//! Bounded execution telemetry and receipt collection for compute backends.

use super::registry::support::{FallbackReason, OperationId, StrategySelection};
use super::{Architecture, Backend, PipelineTelemetrySample};

#[path = "telemetry/eager_cpu.rs"]
mod eager_cpu;
pub(super) use eager_cpu::pipeline_timestamp;
pub(crate) use eager_cpu::{
    begin_eager_cpu_operation_telemetry, cancel_eager_cpu_operation_telemetry,
    finish_eager_cpu_operation_telemetry, finish_eager_cpu_operation_telemetry_with_selection,
    record_eager_cpu_operation_receipt_with_selection,
    record_eager_cpu_operation_receipt_with_selection_and_receipts,
};

use crate::raster::{DynamicImage, Mode};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[path = "telemetry/origins.rs"]
mod origins;
pub use origins::PipelineTelemetryOrigin;
pub(crate) use origins::{
    RestorePipelineOperationOrigins, capture_active_origin, enter_operation_origins,
    origin_for_event, replace_active_origin,
};

/// One embedded WGSL shader variant observed at least once by a GPU dispatch.
///
/// `shader_file` is the checked-in WGSL asset name. `variant_name` identifies
/// the public registry key or an internal multi-pass/fusion variant. Keeping
/// both fields makes the report useful when several dispatch variants share a
/// source file.
#[derive(Debug, Clone, Copy)]
pub struct GpuShaderDispatchTelemetry {
    /// Public registry key or internal pipeline variant.
    pub variant_name: &'static str,
    /// Checked-in WGSL file name.
    pub shader_file: &'static str,
    /// Number of dispatch commands encoded for this variant.
    pub dispatches: u64,
    /// Total workgroups submitted for this variant.
    pub workgroups: u64,
}

#[derive(Debug, Default)]
struct GpuShaderDispatchCounters {
    dispatches: u64,
    workgroups: u64,
}

/// Resource counters attached to one completed backend execution sample.
///
/// These counters are deliberately optional at the receipt boundary: the GPU
/// path can observe its transfer and retained-buffer sizes, while CPU/SIMD
/// allocations are not globally instrumented by the benchmark collector yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct PipelineResourceTelemetry {
    /// Host bytes written to the backend input resource.
    pub upload_bytes: u64,
    /// Result bytes made host-visible for readback, through a staging copy or
    /// a directly mapped primary buffer. This is readback volume, not a count
    /// of physical device copies; those are recorded by full_frame_copy_count.
    pub readback_bytes: u64,
    /// Padded bytes written for secondary images and LUT resources.
    pub auxiliary_bytes: u64,
    /// Padded bytes written for per-operation parameters.
    pub parameter_bytes: u64,
    /// Bytes retained by the reusable GPU working-set pool after completion.
    pub retained_cache_bytes: u64,
    /// Number of explicitly recorded full-frame backend/device copies.
    /// CPU/SIMD output allocation is not inferred as a copy from equal-sized
    /// buffers; their host handoffs are represented separately by operation
    /// telemetry.
    pub full_frame_copy_count: u64,
    /// Number of logical mode-widening conversions before backend execution.
    pub mode_conversion_count: u64,
    /// Number of owned host output-buffer boundaries observed by CPU/SIMD.
    /// This is intentionally not a process-global allocator count.
    pub host_buffer_count: u64,
    /// Sum of the owned host output-buffer sizes observed at those boundaries.
    pub host_buffer_bytes: u64,
    /// Maximum simultaneously live input/output host bytes at a boundary.
    pub peak_live_host_bytes: u64,
    /// Number of public operations executed through a fused backend path.
    /// This is zero for an ordinary unfused batch and is not a correctness
    /// or dispatch-count estimate.
    pub fused_operation_count: u64,
    /// Number of checked host pixel buffers allocated during execution.
    pub host_allocation_count: u64,
    /// Sum of checked host pixel-buffer sizes allocated during execution.
    pub host_allocated_bytes: u64,
}

/// One concrete CPU strategy selected within a public operation.
#[derive(Debug, Clone, Copy)]
pub struct PipelineStrategyTelemetry {
    /// Operation owning this strategy, including a composed child operation.
    pub operation: OperationId,
    /// Exact source mode of the selected strategy.
    pub mode: Mode,
    /// Architecture supplied by the execution context before strategy selection.
    pub requested_architecture: Architecture,
    /// Architecture selected for this strategy.
    pub architecture: Architecture,
    /// Reason for selecting a fallback, if any.
    pub fallback: Option<FallbackReason>,
}

/// Evidence for one public operation inside a backend execution.
///
/// The path is a small controlled vocabulary. Vector means a vector kernel
/// processed at least one block; native-identity means the operation preserves
/// its input pixels and needs no pixel kernel (the enclosing result boundary
/// may still allocate an owned output); native-copy is for bandwidth operations
/// such as crop; scalar-control is the scalar part of a valid SIMD-capable
/// operation (geometry, validation, or a tail). CPU identifies routing through
/// the CPU backend and does not assert that the operation succeeded.
/// Unsupported means strict SIMD rejected it during contextual preflight.
#[derive(Debug, Clone)]
pub struct PipelineOperationTelemetry {
    /// Registry key for the public pipeline operation.
    pub operation: &'static str,
    /// Controlled execution-path classification.
    pub path: &'static str,
    /// CPU architecture selected by the prepared operation, when available.
    pub selected_architecture: Option<Architecture>,
    /// Strategy fallbacks selected while executing this operation.
    ///
    /// This records mode/architecture strategy selection only. Backend routing
    /// fallback remains in [`PipelineTelemetry`]. Composite operations can
    /// retain more than one reason when their child strategies differ. `None`
    /// means this execution path did not provide a prepared selection; an empty
    /// list means a selection was recorded without a strategy fallback.
    pub strategy_fallbacks: Option<Vec<FallbackReason>>,
    /// Individual selections, including children of composed operations.
    pub strategy_selections: Vec<PipelineStrategyTelemetry>,
    /// Number of vector blocks processed by the operation.
    pub vector_block_count: u64,
    /// Number of scalar tail elements processed after vector blocks.
    pub scalar_tail_count: u64,
    /// Number of logical mode conversions attributable to this operation.
    pub mode_conversion_count: u64,
    /// Number of backend handoffs attributable to this operation.
    pub handoff_count: u64,
    /// Public workflow call that created this operation, when captured.
    #[doc(hidden)]
    pub source: Option<PipelineTelemetryOrigin>,
}

#[derive(Debug, Clone)]
struct PipelineOperationSample {
    operation: &'static str,
    path: &'static str,
    selected_architecture: Option<Architecture>,
    strategy_fallbacks: Option<Vec<FallbackReason>>,
    strategy_selections: Vec<PipelineStrategyTelemetry>,
    vector_block_count: u64,
    scalar_tail_count: u64,
    mode_conversion_count: u64,
    handoff_count: u64,
    source: Option<PipelineTelemetryOrigin>,
}

/// Safe, thread-local allocation counters for checked host pixel buffers.
///
/// This intentionally does not replace a process allocator profiler. It
/// observes allocations at the repository's checked pixel-buffer boundary so
/// benchmark receipts can distinguish known image-buffer ownership from
/// unobserved allocator activity in dependencies and bindings.
#[derive(Debug, Clone, Copy, Default)]
pub struct PipelineAllocationTelemetry {
    /// Number of checked host pixel buffers allocated.
    pub allocation_count: u64,
    /// Sum of checked host pixel-buffer sizes.
    pub allocated_bytes: u64,
}

/// Start bounded host-buffer telemetry for a backend execution.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn host_resource_telemetry(img: &DynamicImage) -> PipelineResourceTelemetry {
    let bytes = img.as_bytes().len() as u64;
    PipelineResourceTelemetry {
        host_buffer_count: u64::from(bytes != 0),
        host_buffer_bytes: bytes,
        peak_live_host_bytes: bytes,
        ..PipelineResourceTelemetry::default()
    }
}

/// Account for one owned output buffer crossing a backend operation boundary.
/// Internal allocator activity inside a kernel remains deliberately outside
/// this receipt; the counters describe observable working-buffer ownership.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn account_host_buffer_boundary(
    telemetry: &mut PipelineResourceTelemetry,
    before: &DynamicImage,
    after: &DynamicImage,
) {
    let before_bytes = before.as_bytes().len() as u64;
    let after_bytes = after.as_bytes().len() as u64;
    telemetry.host_buffer_count = telemetry.host_buffer_count.saturating_add(1);
    telemetry.host_buffer_bytes = telemetry.host_buffer_bytes.saturating_add(after_bytes);
    telemetry.peak_live_host_bytes = telemetry
        .peak_live_host_bytes
        .max(before_bytes.saturating_add(after_bytes));
    record_pipeline_operation_mode_conversion(u64::from(before.mode() != after.mode()));
    if before.mode() != after.mode() {
        telemetry.mode_conversion_count = telemetry.mode_conversion_count.saturating_add(1);
    }
}

#[derive(Debug, Clone)]
pub(super) struct PipelineTelemetry {
    pub(super) requested_backend: Option<Backend>,
    pub(super) actual_backend: Backend,
    pub(super) operation_count: usize,
    pub(super) route_ns: u64,
    pub(super) validation_ns: u64,
    pub(super) backend_ns: u64,
    pub(super) dispatch_count: Option<u64>,
    pub(super) fallback_reason: Option<String>,
    pub(super) resource: Option<PipelineResourceTelemetry>,
    pub(super) resize_coeff_cache_hits: u64,
    pub(super) resize_coeff_cache_misses: u64,
}

static GPU_SHADER_COVERAGE_ENABLED: AtomicBool = AtomicBool::new(false);
static GPU_SHADER_COVERAGE: OnceLock<
    Mutex<BTreeMap<(&'static str, &'static str), GpuShaderDispatchCounters>>,
> = OnceLock::new();

thread_local! {
    static PIPELINE_TELEMETRY_ENABLED: Cell<bool> = const { Cell::new(false) };
    static LAST_PIPELINE_TELEMETRY: RefCell<Option<PipelineTelemetry>> = const { RefCell::new(None) };
    static LAST_PIPELINE_RESOURCE_TELEMETRY: RefCell<Option<PipelineResourceTelemetry>> = const { RefCell::new(None) };
    static LAST_PIPELINE_BACKEND_OVERRIDE: RefCell<Option<(Backend, String)>> = const { RefCell::new(None) };
    static LAST_PIPELINE_DISPATCH_COUNT: RefCell<Option<u64>> = const { RefCell::new(None) };
    static LAST_PIPELINE_RESIZE_CACHE_STATS: RefCell<(u64, u64)> = const { RefCell::new((0, 0)) };
    static LAST_PIPELINE_ALLOCATION_TELEMETRY: RefCell<PipelineAllocationTelemetry> = const { RefCell::new(PipelineAllocationTelemetry { allocation_count: 0, allocated_bytes: 0 }) };
    static LAST_PIPELINE_OPERATION_TELEMETRY: RefCell<Vec<PipelineOperationSample>> = const { RefCell::new(Vec::new()) };
    static ACTIVE_PIPELINE_OPERATION_TELEMETRY: RefCell<Vec<PipelineOperationSample>> = const { RefCell::new(Vec::new()) };
    static PENDING_PIPELINE_HANDOFFS: RefCell<u64> = const { RefCell::new(0) };
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn set_pipeline_telemetry_enabled(enabled: bool) -> bool {
    let previous = PIPELINE_TELEMETRY_ENABLED.with(|setting| setting.replace(enabled));
    if !enabled {
        LAST_PIPELINE_TELEMETRY.with(|last| {
            *last.borrow_mut() = None;
        });
        super::phase_telemetry::clear();
        LAST_PIPELINE_RESOURCE_TELEMETRY.with(|last| {
            *last.borrow_mut() = None;
        });
        LAST_PIPELINE_BACKEND_OVERRIDE.with(|last| {
            *last.borrow_mut() = None;
        });
        LAST_PIPELINE_DISPATCH_COUNT.with(|last| {
            *last.borrow_mut() = None;
        });
        LAST_PIPELINE_RESIZE_CACHE_STATS.with(|last| {
            *last.borrow_mut() = (0, 0);
        });
        LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
            last.borrow_mut().clear();
        });
        ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
            active.borrow_mut().clear();
        });
        PENDING_PIPELINE_HANDOFFS.with(|pending| {
            *pending.borrow_mut() = 0;
        });
        reset_pipeline_allocation_telemetry();
    }
    previous
}

pub(super) fn set_gpu_shader_coverage_enabled(enabled: bool) -> bool {
    let previous = GPU_SHADER_COVERAGE_ENABLED.swap(enabled, Ordering::Relaxed);
    if !enabled
        && let Some(coverage) = GPU_SHADER_COVERAGE.get()
        && let Ok(mut coverage) = coverage.lock()
    {
        coverage.clear();
    }
    previous
}

#[cfg(feature = "gpu")]
pub(crate) fn record_gpu_shader_dispatch(
    variant_name: &'static str,
    shader_file: &'static str,
    workgroups: u64,
) {
    if !GPU_SHADER_COVERAGE_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    let coverage = GPU_SHADER_COVERAGE.get_or_init(|| Mutex::new(BTreeMap::new()));
    let Ok(mut coverage) = coverage.lock() else {
        return;
    };
    let counters = coverage.entry((variant_name, shader_file)).or_default();
    counters.dispatches = counters.dispatches.saturating_add(1);
    counters.workgroups = counters.workgroups.saturating_add(workgroups);
}

pub(super) fn take_gpu_shader_coverage() -> Vec<GpuShaderDispatchTelemetry> {
    let Some(coverage) = GPU_SHADER_COVERAGE.get() else {
        return Vec::new();
    };
    let Ok(mut coverage) = coverage.lock() else {
        return Vec::new();
    };
    let counters = std::mem::take(&mut *coverage);
    counters
        .into_iter()
        .map(
            |((variant_name, shader_file), counters)| GpuShaderDispatchTelemetry {
                variant_name,
                shader_file,
                dispatches: counters.dispatches,
                workgroups: counters.workgroups,
            },
        )
        .collect()
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn reset_pipeline_allocation_telemetry() {
    LAST_PIPELINE_ALLOCATION_TELEMETRY.with(|last| {
        *last.borrow_mut() = PipelineAllocationTelemetry::default();
    });
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn take_pipeline_allocation_telemetry() -> PipelineAllocationTelemetry {
    LAST_PIPELINE_ALLOCATION_TELEMETRY.with(|last| std::mem::take(&mut *last.borrow_mut()))
}

/// Clears operation-level records before a new managed pipeline sample.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn reset_pipeline_operation_telemetry() {
    LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
        last.borrow_mut().clear();
    });
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        active.borrow_mut().clear();
    });
    PENDING_PIPELINE_HANDOFFS.with(|pending| {
        *pending.borrow_mut() = 0;
    });
}

/// Collects operation receipts from multiple ordered materialization steps.
///
/// Each lazy image evaluation writes into the thread-local receipt list. This
/// collector drains those receipts between steps and restores them in order
/// before a terminal operation records its own receipt.
pub(crate) struct PipelineOperationTelemetryCapture {
    enabled: bool,
    restored: bool,
    samples: Vec<PipelineOperationSample>,
    previous_samples: Option<Vec<PipelineOperationSample>>,
    previous_active: Option<Vec<PipelineOperationSample>>,
    previous_handoffs: Option<u64>,
}

impl PipelineOperationTelemetryCapture {
    /// Starts a fresh ordered receipt capture when telemetry is enabled.
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    pub(crate) fn begin() -> Self {
        let enabled = pipeline_telemetry_enabled();
        if enabled {
            reset_pipeline_operation_telemetry();
        }
        Self {
            enabled,
            restored: false,
            samples: Vec::new(),
            previous_samples: None,
            previous_active: None,
            previous_handoffs: None,
        }
    }

    /// Starts a nested capture without discarding the caller's ordered receipts.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn begin_preserving_current() -> Self {
        let enabled = pipeline_telemetry_enabled();
        let mut capture = Self {
            enabled,
            restored: false,
            samples: Vec::new(),
            previous_samples: None,
            previous_active: None,
            previous_handoffs: None,
        };
        if enabled {
            capture.previous_samples = Some(
                LAST_PIPELINE_OPERATION_TELEMETRY
                    .with(|last| std::mem::take(&mut *last.borrow_mut())),
            );
            capture.previous_active = Some(
                ACTIVE_PIPELINE_OPERATION_TELEMETRY
                    .with(|active| std::mem::take(&mut *active.borrow_mut())),
            );
            capture.previous_handoffs = Some(
                PENDING_PIPELINE_HANDOFFS
                    .with(|pending| std::mem::take(&mut *pending.borrow_mut())),
            );
        }
        capture
    }

    /// Saves receipts emitted by the most recently completed materialization.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn capture(&mut self) {
        if !self.enabled {
            return;
        }
        LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
            self.samples.append(&mut *last.borrow_mut());
        });
    }

    /// Restores captured receipts before the next operation appends its own.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn restore(&mut self) {
        if !self.enabled || self.restored {
            return;
        }
        self.capture();
        if let Some(mut previous_samples) = self.previous_samples.take() {
            previous_samples.append(&mut self.samples);
            LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
                *last.borrow_mut() = previous_samples;
            });
            let previous_active = self.previous_active.take().unwrap_or_default();
            ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
                *active.borrow_mut() = previous_active;
            });
            let previous_handoffs = self.previous_handoffs.take().unwrap_or_default();
            PENDING_PIPELINE_HANDOFFS.with(|pending| {
                *pending.borrow_mut() = previous_handoffs;
            });
            self.restored = true;
            return;
        }
        LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
            last.borrow_mut().append(&mut self.samples);
        });
        self.restored = true;
    }
}

impl Drop for PipelineOperationTelemetryCapture {
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    fn drop(&mut self) {
        self.restore();
    }
}

/// Takes operation-level execution evidence collected on this thread.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub fn take_pipeline_operation_telemetry() -> Vec<PipelineOperationTelemetry> {
    LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
        last.borrow_mut()
            .drain(..)
            .map(|sample| PipelineOperationTelemetry {
                operation: sample.operation,
                path: sample.path,
                selected_architecture: sample.selected_architecture,
                strategy_fallbacks: sample.strategy_fallbacks,
                strategy_selections: sample.strategy_selections,
                vector_block_count: sample.vector_block_count,
                scalar_tail_count: sample.scalar_tail_count,
                mode_conversion_count: sample.mode_conversion_count,
                handoff_count: sample.handoff_count,
                source: sample.source.clone(),
            })
            .collect()
    })
}

/// Restores logical order after a group of operation receipts completed LIFO.
// TODO(pillow-rs#3ptb): verify grouped receipt order and pending-handoff
// attribution in frozen CPU receipt cases.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn restore_pipeline_operation_telemetry_order(count: usize) {
    if !pipeline_telemetry_enabled() || count < 2 {
        return;
    }
    LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
        let mut samples = last.borrow_mut();
        if samples.len() >= count {
            let start = samples.len() - count;
            samples[start..].reverse();
        }
    });
}

/// Begin evidence collection for one logical operation.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn begin_pipeline_operation_telemetry(operation: &'static str) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        active.borrow_mut().push(PipelineOperationSample {
            operation,
            // An adapter starts in scalar control until it proves that a
            // vector block or a native-copy path actually ran.
            path: "scalar-control",
            selected_architecture: None,
            strategy_fallbacks: None,
            strategy_selections: Vec::new(),
            vector_block_count: 0,
            scalar_tail_count: 0,
            mode_conversion_count: 0,
            handoff_count: PENDING_PIPELINE_HANDOFFS
                .with(|pending| std::mem::take(&mut *pending.borrow_mut())),
            source: origin_for_event(operation),
        });
    });
}

/// Mark the active operation's data path.
// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_operation_path(path: &'static str) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        if let Some(sample) = active.borrow_mut().last_mut() {
            // A fused executor may add the generic native-copy label after
            // an adapter has identified its architecture-specific kernel.
            // Preserve the more precise AVX2 receipt in that case.
            if sample.path == "avx2-transpose" && path == "native-copy" {
                return;
            }
            sample.path = path;
        }
    });
}

/// Add vector-block evidence to the active operation.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_operation_vector_blocks(count: u64) {
    if !pipeline_telemetry_enabled() || count == 0 {
        return;
    }
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        if let Some(sample) = active.borrow_mut().last_mut() {
            // A native-copy kernel may use vector loads/stores for bandwidth
            // without being an arithmetic vector kernel. Preserve that more
            // specific classification while still promoting ordinary
            // scalar-control samples to `vector` when their data plane proves
            // that at least one vector block ran.
            if sample.path != "native-copy" {
                sample.path = "vector";
            }
            sample.vector_block_count = sample.vector_block_count.saturating_add(count);
        }
    });
}

/// Add scalar-tail evidence to the active operation.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_operation_scalar_tail(count: u64) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        if let Some(sample) = active.borrow_mut().last_mut() {
            sample.scalar_tail_count = sample.scalar_tail_count.saturating_add(count);
        }
    });
}

/// Add an operation-local mode-conversion count.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_operation_mode_conversion(count: u64) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    let recorded_active = ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        let mut active = active.borrow_mut();
        if let Some(sample) = active.last_mut() {
            sample.mode_conversion_count = sample.mode_conversion_count.saturating_add(count);
            true
        } else {
            false
        }
    });
    if !recorded_active {
        LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
            if let Some(sample) = last.borrow_mut().last_mut() {
                sample.mode_conversion_count = sample.mode_conversion_count.saturating_add(count);
            }
        });
    }
}

/// Add an operation-local backend handoff count.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_operation_handoff(count: u64) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    let recorded_active = ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        if let Some(sample) = active.borrow_mut().last_mut() {
            sample.handoff_count = sample.handoff_count.saturating_add(count);
            true
        } else {
            false
        }
    });
    if !recorded_active {
        PENDING_PIPELINE_HANDOFFS.with(|pending| {
            let mut pending = pending.borrow_mut();
            *pending = pending.saturating_add(count);
        });
    }
}

/// Finish evidence collection for one logical operation.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn finish_pipeline_operation_telemetry() {
    if !pipeline_telemetry_enabled() {
        return;
    }
    let Some(sample) = ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| active.borrow_mut().pop())
    else {
        return;
    };
    LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
        last.borrow_mut().push(sample);
    });
}

/// Record an operation rejected before backend execution.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_operation_unsupported(operation: &'static str) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_OPERATION_TELEMETRY.with(|last| {
        last.borrow_mut().push(PipelineOperationSample {
            operation,
            path: "unsupported",
            selected_architecture: None,
            strategy_fallbacks: None,
            strategy_selections: Vec::new(),
            vector_block_count: 0,
            scalar_tail_count: 0,
            mode_conversion_count: 0,
            handoff_count: 0,
            source: origin_for_event(operation),
        });
    });
}

/// Record the concrete mode/architecture strategy selected for an operation.
// VERIFY: source=reviewed@2027-01-02/injected-architecture; parity=pending; benchmark=n/a
pub(crate) fn record_pipeline_operation_selection(selection: &StrategySelection) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        if let Some(sample) = active.borrow_mut().last_mut() {
            sample.selected_architecture = Some(selection.implementation.architecture);
            sample.strategy_selections.push(PipelineStrategyTelemetry {
                operation: selection.implementation.operation,
                mode: selection.implementation.mode,
                requested_architecture: selection.requested_architecture,
                architecture: selection.implementation.architecture,
                fallback: selection.fallback,
            });
            let fallbacks = sample.strategy_fallbacks.get_or_insert_with(Vec::new);
            if let Some(reason) = selection.fallback
                && !fallbacks.contains(&reason)
            {
                fallbacks.push(reason);
            }
        }
    });
}

/// Clear architecture selection when a composite operation runs child plans
/// whose architecture cannot yet be represented by one operation receipt.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn clear_pipeline_operation_architecture() {
    if !pipeline_telemetry_enabled() {
        return;
    }
    ACTIVE_PIPELINE_OPERATION_TELEMETRY.with(|active| {
        if let Some(sample) = active.borrow_mut().last_mut() {
            sample.selected_architecture = None;
        }
    });
}

/// Records one checked host pixel-buffer allocation for the active managed
/// benchmark sample.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_allocation(bytes: usize) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_ALLOCATION_TELEMETRY.with(|last| {
        let mut sample = last.borrow_mut();
        sample.allocation_count = sample.allocation_count.saturating_add(1);
        sample.allocated_bytes = sample.allocated_bytes.saturating_add(bytes as u64);
    });
}

// VERIFY: source=reviewed@2027-01-02/paste-full-rgb; parity=pending; benchmark=pending
pub(crate) fn pipeline_telemetry_enabled() -> bool {
    PIPELINE_TELEMETRY_ENABLED.with(Cell::get)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn take_pipeline_telemetry() -> Option<PipelineTelemetrySample> {
    LAST_PIPELINE_TELEMETRY.with(|last| {
        last.borrow_mut().take().map(|sample| {
            (
                sample.requested_backend,
                sample.actual_backend,
                sample.operation_count,
                sample.route_ns,
                sample.validation_ns,
                sample.backend_ns,
                sample.dispatch_count,
                sample.fallback_reason,
                sample.resource,
                sample.resize_coeff_cache_hits,
                sample.resize_coeff_cache_misses,
            )
        })
    })
}

/// Record a resize coefficient cache hit for the current timed pipeline.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_resize_coeff_cache_hit() {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_RESIZE_CACHE_STATS.with(|stats| {
        let mut stats = stats.borrow_mut();
        stats.0 = stats.0.saturating_add(1);
    });
}

/// Record a resize coefficient cache miss for the current timed pipeline.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_resize_coeff_cache_miss() {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_RESIZE_CACHE_STATS.with(|stats| {
        let mut stats = stats.borrow_mut();
        stats.1 = stats.1.saturating_add(1);
    });
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn take_pipeline_resize_coeff_cache_stats() -> (u64, u64) {
    LAST_PIPELINE_RESIZE_CACHE_STATS.with(|stats| std::mem::take(&mut *stats.borrow_mut()))
}

// This recorder is shared by CPU/SIMD and the optional GPU executor. The
// recorder remains a no-op unless benchmark telemetry is explicitly enabled.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn record_pipeline_resource_telemetry(resource: PipelineResourceTelemetry) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_RESOURCE_TELEMETRY.with(|last| {
        *last.borrow_mut() = Some(resource);
    });
}

/// Record the dispatch count observed by a backend after its internal plan
/// rewrites.  The router cannot derive this for GPU point-op fusion because
/// it only sees the unfused public operation list.
#[cfg(feature = "gpu")]
pub(crate) fn record_pipeline_dispatch_count(count: u64) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_DISPATCH_COUNT.with(|last| {
        *last.borrow_mut() = Some(count);
    });
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn take_pipeline_dispatch_count() -> Option<u64> {
    LAST_PIPELINE_DISPATCH_COUNT.with(|last| last.borrow_mut().take())
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn take_pipeline_resource_telemetry() -> Option<PipelineResourceTelemetry> {
    LAST_PIPELINE_RESOURCE_TELEMETRY.with(|last| last.borrow_mut().take())
}

/// Record a backend-internal fallback so the public receipt reports the
/// executor that actually produced pixels, not only the router's request.
#[cfg(feature = "gpu")]
pub(crate) fn record_pipeline_backend_fallback(reason: impl Into<String>) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    restore_pipeline_backend_override((Backend::Cpu, reason.into()));
    record_pipeline_operation_handoff(1);
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn take_pipeline_backend_override() -> Option<(Backend, String)> {
    LAST_PIPELINE_BACKEND_OVERRIDE.with(|last| last.borrow_mut().take())
}

/// Preserve a terminal backend identity while a segmented executor unwinds.
///
/// A GPU pipeline may execute an exact host-controlled prefix and then copy
/// or transform that result in a final GPU segment. The prefix must not leave
/// its CPU override attached to the outer receipt, but its fallback reason is
/// still useful evidence. Segmentation uses this setter after it has observed
/// the suffix executor; unlike [`record_pipeline_backend_fallback`], it does
/// not count another backend handoff.
#[cfg(feature = "gpu")]
pub(crate) fn restore_pipeline_backend_override(override_value: (Backend, String)) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_BACKEND_OVERRIDE.with(|last| {
        *last.borrow_mut() = Some(override_value);
    });
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn record_pipeline_telemetry(sample: PipelineTelemetry) {
    if !pipeline_telemetry_enabled() {
        return;
    }
    LAST_PIPELINE_TELEMETRY.with(|last| {
        *last.borrow_mut() = Some(sample);
    });
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn elapsed_ns(start: Option<Instant>) -> u64 {
    start
        .map(|start| start.elapsed().as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}
