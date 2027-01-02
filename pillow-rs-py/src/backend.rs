use crate::*;
use pyo3::{pyfunction, wrap_pyfunction};

type MigrationGpuAdapterTuple = (
    Option<usize>,
    String,
    u32,
    u32,
    String,
    String,
    String,
    String,
);

#[pyfunction]
fn enable_backend(name: &str) -> PyResult<bool> {
    match pillow_rs::Backend::parse(name) {
        Some(b) => pillow_rs::enable_backend(b).map_err(map_error),
        None => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "unknown backend: {}",
            name
        ))),
    }
}

/// Deactivate a compute backend. Returns true if it was active.
#[pyfunction]
fn disable_backend(name: &str) -> PyResult<bool> {
    match pillow_rs::Backend::parse(name) {
        Some(b) => pillow_rs::disable_backend(b).map_err(map_error),
        None => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "unknown backend: {}",
            name
        ))),
    }
}

/// List backend implementations compiled into this extension.
#[pyfunction]
fn available_backends() -> Vec<String> {
    pillow_rs::available_backends()
        .iter()
        .map(|b| format!("{:?}", b).to_lowercase())
        .collect()
}

/// Report whether this extension was compiled with the opt-in Rayon feature.
#[pyfunction]
fn parallel_feature_enabled() -> bool {
    cfg!(feature = "parallel")
}

/// List currently active backends (priority order).
#[pyfunction]
fn active_backends() -> PyResult<Vec<String>> {
    Ok(pillow_rs::active_backends()
        .map_err(map_error)?
        .into_iter()
        .map(|b| format!("{:?}", b).to_lowercase())
        .collect())
}

/// Check if a specific backend is active.
#[pyfunction]
fn backend_enabled(name: &str) -> PyResult<bool> {
    match pillow_rs::Backend::parse(name) {
        Some(b) => pillow_rs::backend_enabled(b).map_err(map_error),
        None => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "unknown backend: {}",
            name
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-01/receipt-contract; parity=pending; benchmark=n/a
#[cfg(feature = "test-api")]
#[pyfunction]
fn _set_migration_target_architecture(name: &str) -> PyResult<()> {
    let architecture = migration_architecture(name)?;
    pillow_rs::set_migration_test_cpu_architecture(architecture);
    Ok(())
}

// VERIFY: source=reviewed@2027-01-01/receipt-architecture; parity=pending; benchmark=n/a
#[cfg(feature = "test-api")]
fn migration_architecture(name: &str) -> PyResult<pillow_rs::Architecture> {
    pillow_rs::Architecture::ALL
        .into_iter()
        .find(|architecture| architecture.name() == name)
        .ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!("unknown CPU architecture: {name}"))
        })
}

// VERIFY: source=reviewed@2027-01-01/receipt-declarations; parity=pending; benchmark=n/a
#[cfg(feature = "test-api")]
#[pyfunction]
fn _migration_cpu_strategy_declarations(
    operation: &str,
    mode: &str,
    requested: &str,
) -> PyResult<Vec<(&'static str, bool)>> {
    let operation = pillow_rs::OperationId::ALL
        .iter()
        .copied()
        .find(|id| format!("{id:?}") == operation)
        .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("unknown CPU operation"))?;
    let mode = pillow_rs::Mode::from_pillow_name(mode)
        .or_else(|| pillow_rs::Mode::from_rust_name(mode))
        .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("unknown CPU mode"))?;
    let context = pillow_rs::ExecutionContext::new(
        pillow_rs::Backend::Cpu,
        migration_architecture(requested)?,
    );
    let pillow_rs::ModeSupport::Supported {
        default,
        architectures,
        ..
    } = operation.support().for_mode(mode)
    else {
        return Ok(Vec::new());
    };
    Ok(std::iter::once(&default)
        .chain(architectures)
        .filter(|implementation| {
            implementation.id.operation == operation
                && implementation.id.mode == mode
                && implementation.compiled
                && context.permits_architecture(implementation.id.architecture)
                && context.supports_architecture(implementation.id.architecture)
                && implementation
                    .requires
                    .iter()
                    .all(|&arch| context.supports_architecture(arch))
        })
        .map(|implementation| {
            (
                implementation.id.architecture.name(),
                implementation.guard == pillow_rs::StrategyGuard::Always,
            )
        })
        .collect())
}

// VERIFY: source=reviewed@2027-01-02/declaration-audit; parity=pending; benchmark=n/a
#[cfg(feature = "test-api")]
#[pyfunction]
fn _migration_audit_cpu_strategy_declarations() -> PyResult<usize> {
    pillow_rs::audit_cpu_strategy_declarations()
        .map_err(|error| pyo3::exceptions::PyRuntimeError::new_err(error.to_string()))
}

#[pyfunction]
fn _migration_gpu_adapter_info() -> Option<MigrationGpuAdapterTuple> {
    pillow_rs::selected_gpu_adapter_info().map(gpu_adapter_tuple)
}

/// Return the host-selected architecture for compact parity run identity.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
#[pyfunction]
fn _migration_detected_architecture() -> &'static str {
    pillow_rs::Architecture::detected_host().name()
}

#[pyfunction]
fn _migration_gpu_adapter_inventory() -> Vec<MigrationGpuAdapterTuple> {
    pillow_rs::gpu_adapter_inventory()
        .into_iter()
        .map(gpu_adapter_tuple)
        .collect()
}

fn gpu_adapter_tuple(info: pillow_rs::GpuAdapterInfo) -> MigrationGpuAdapterTuple {
    (
        info.selection_index,
        info.name,
        info.vendor,
        info.device,
        info.device_type,
        info.backend,
        info.driver,
        info.driver_info,
    )
}

/// Enable or disable bounded image-pipeline execution telemetry.
#[pyfunction]
fn set_pipeline_telemetry(enabled: bool) -> bool {
    pillow_rs::Backend::set_pipeline_telemetry_enabled(enabled)
}

/// Set the public workflow origin attached to subsequent telemetry.
#[pyfunction]
fn set_pipeline_telemetry_origin(
    step_id: Option<&str>,
    surface: Option<&str>,
    operation: Option<&str>,
) -> PyResult<Option<(String, String, String)>> {
    let origin = match (step_id, surface, operation) {
        (Some(step_id), Some(surface), Some(operation))
            if !step_id.is_empty() && !surface.is_empty() && !operation.is_empty() =>
        {
            Some(pillow_rs::PipelineTelemetryOrigin {
                step_id: step_id.to_owned(),
                surface: surface.to_owned(),
                operation: operation.to_owned(),
            })
        }
        (None, None, None) => None,
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "workflow telemetry origin requires three non-empty strings or three nulls",
            ));
        }
    };
    let previous = pillow_rs::Backend::set_pipeline_telemetry_origin(origin);
    Ok(previous.map(|origin| (origin.step_id, origin.surface, origin.operation)))
}

/// Take the most recent completed image-pipeline telemetry sample for this
/// thread, or return ``None`` when no sample is available.
// VERIFY: source=reviewed@2027-01-02/injected-architecture; parity=pending; benchmark=n/a
fn pipeline_operation_telemetry_to_py(
    py: Python<'_>,
    samples: Vec<pillow_rs::PipelineOperationTelemetry>,
) -> PyResult<Py<PyAny>> {
    let values = PyList::empty(py);
    for sample in samples {
        let value = PyDict::new(py);
        value.set_item("operation", sample.operation)?;
        value.set_item("path", sample.path)?;
        value.set_item(
            "selected_architecture",
            sample
                .selected_architecture
                .map(|architecture| architecture.name()),
        )?;
        if let Some(reasons) = sample.strategy_fallbacks {
            let strategy_fallbacks = PyList::empty(py);
            for reason in reasons {
                strategy_fallbacks.append(reason.name())?;
            }
            value.set_item("strategy_fallbacks", strategy_fallbacks)?;
        } else {
            value.set_item("strategy_fallbacks", py.None())?;
        }
        let selections = PyList::empty(py);
        for selection in sample.strategy_selections {
            let entry = PyDict::new(py);
            entry.set_item("operation", format!("{:?}", selection.operation))?;
            entry.set_item(
                "mode",
                selection
                    .mode
                    .pillow_name()
                    .or_else(|| selection.mode.rust_name()),
            )?;
            entry.set_item(
                "requested_architecture",
                selection.requested_architecture.name(),
            )?;
            entry.set_item("architecture", selection.architecture.name())?;
            entry.set_item("fallback", selection.fallback.map(|reason| reason.name()))?;
            selections.append(entry)?;
        }
        value.set_item("strategy_selections", selections)?;
        value.set_item("vector_block_count", sample.vector_block_count)?;
        value.set_item("scalar_tail_count", sample.scalar_tail_count)?;
        value.set_item("mode_conversion_count", sample.mode_conversion_count)?;
        value.set_item("handoff_count", sample.handoff_count)?;
        if let Some(source) = sample.source {
            let source_dict = PyDict::new(py);
            source_dict.set_item("step_id", source.step_id)?;
            source_dict.set_item("surface", source.surface)?;
            source_dict.set_item("operation", source.operation)?;
            value.set_item("source", source_dict)?;
        } else {
            value.set_item("source", py.None())?;
        }
        values.append(value)?;
    }
    Ok(values.into())
}

fn pipeline_telemetry_without_summary(
    py: Python<'_>,
    operation_telemetry: Vec<pillow_rs::PipelineOperationTelemetry>,
    phase_timings: (Option<u64>, Option<u64>, Option<u64>),
) -> PyResult<Option<Py<PyAny>>> {
    if operation_telemetry.is_empty() && phase_timings == (None, None, None) {
        return Ok(None);
    }
    let result = PyDict::new(py);
    if !operation_telemetry.is_empty() {
        result.set_item(
            "operation_telemetry",
            pipeline_operation_telemetry_to_py(py, operation_telemetry)?,
        )?;
    }
    telemetry::set_pipeline_phase_diagnostics(&result, phase_timings)?;
    Ok(Some(result.into()))
}

#[pyfunction]
fn take_pipeline_telemetry(py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
    let operation_telemetry = pillow_rs::Backend::take_pipeline_operation_telemetry();
    let phase_timings = pillow_rs::Backend::take_pipeline_phase_timings();
    let Some((
        requested_backend,
        actual_backend,
        operation_count,
        route_ns,
        validation_ns,
        backend_ns,
        dispatch_count,
        fallback_reason,
        resource,
        resize_coeff_cache_hits,
        resize_coeff_cache_misses,
    )) = pillow_rs::Backend::take_pipeline_telemetry()
    else {
        return pipeline_telemetry_without_summary(py, operation_telemetry, phase_timings);
    };

    let result = PyDict::new(py);
    result.set_item(
        "requested_backend",
        requested_backend.map(|backend| format!("{:?}", backend).to_lowercase()),
    )?;
    result.set_item(
        "actual_backend",
        format!("{:?}", actual_backend).to_lowercase(),
    )?;
    result.set_item("operation_count", operation_count)?;
    result.set_item("route_ns", route_ns)?;
    result.set_item("validation_ns", validation_ns)?;
    result.set_item("backend_ns", backend_ns)?;
    result.set_item("dispatch_count", dispatch_count)?;
    result.set_item("fallback_reason", fallback_reason)?;
    result.set_item("resize_coeff_cache_hits", resize_coeff_cache_hits)?;
    result.set_item("resize_coeff_cache_misses", resize_coeff_cache_misses)?;
    result.set_item(
        "operation_telemetry",
        pipeline_operation_telemetry_to_py(py, operation_telemetry)?,
    )?;
    telemetry::set_pipeline_phase_diagnostics(&result, phase_timings)?;
    if let Some(resource) = resource {
        let resource_dict = PyDict::new(py);
        resource_dict.set_item("upload_bytes", resource.upload_bytes)?;
        resource_dict.set_item("readback_bytes", resource.readback_bytes)?;
        resource_dict.set_item("auxiliary_bytes", resource.auxiliary_bytes)?;
        resource_dict.set_item("parameter_bytes", resource.parameter_bytes)?;
        resource_dict.set_item("retained_cache_bytes", resource.retained_cache_bytes)?;
        resource_dict.set_item("full_frame_copy_count", resource.full_frame_copy_count)?;
        resource_dict.set_item("mode_conversion_count", resource.mode_conversion_count)?;
        resource_dict.set_item("host_buffer_count", resource.host_buffer_count)?;
        resource_dict.set_item("host_buffer_bytes", resource.host_buffer_bytes)?;
        resource_dict.set_item("peak_live_host_bytes", resource.peak_live_host_bytes)?;
        resource_dict.set_item("fused_operation_count", resource.fused_operation_count)?;
        resource_dict.set_item("host_allocation_count", resource.host_allocation_count)?;
        resource_dict.set_item("host_allocated_bytes", resource.host_allocated_bytes)?;
        result.set_item("resource", resource_dict)?;
    } else {
        result.set_item("resource", py.None())?;
    }
    Ok(Some(result.into()))
}

/// Enable or disable the bounded GPU shader-dispatch coverage collector.
#[pyfunction]
fn set_gpu_shader_coverage(enabled: bool) -> bool {
    pillow_rs::Backend::set_gpu_shader_coverage_enabled(enabled)
}

/// Take the embedded WGSL shader variants that actually dispatched in this
/// process. This reports shader execution coverage; source line and branch
/// coverage require a separate WGSL instrumentation pass.
#[pyfunction]
fn take_gpu_shader_coverage(py: Python<'_>) -> PyResult<Py<PyAny>> {
    let result = PyList::empty(py);
    for record in pillow_rs::Backend::take_gpu_shader_coverage() {
        let item = PyDict::new(py);
        item.set_item("variant_name", record.variant_name)?;
        item.set_item("shader_file", record.shader_file)?;
        item.set_item("dispatches", record.dispatches)?;
        item.set_item("workgroups", record.workgroups)?;
        result.append(item)?;
    }
    Ok(result.into())
}

// VERIFY: source=reviewed@2027-01-02/declaration-audit-registration; parity=pending; benchmark=pending
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(enable_backend, m)?)?;
    m.add_function(wrap_pyfunction!(disable_backend, m)?)?;
    m.add_function(wrap_pyfunction!(available_backends, m)?)?;
    m.add_function(wrap_pyfunction!(parallel_feature_enabled, m)?)?;
    m.add_function(wrap_pyfunction!(active_backends, m)?)?;
    m.add_function(wrap_pyfunction!(backend_enabled, m)?)?;
    #[cfg(feature = "test-api")]
    m.add_function(wrap_pyfunction!(_set_migration_target_architecture, m)?)?;
    #[cfg(feature = "test-api")]
    m.add_function(wrap_pyfunction!(_migration_cpu_strategy_declarations, m)?)?;
    #[cfg(feature = "test-api")]
    m.add_function(wrap_pyfunction!(
        _migration_audit_cpu_strategy_declarations,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(_migration_gpu_adapter_info, m)?)?;
    m.add_function(wrap_pyfunction!(_migration_detected_architecture, m)?)?;
    m.add_function(wrap_pyfunction!(_migration_gpu_adapter_inventory, m)?)?;
    m.add_function(wrap_pyfunction!(set_pipeline_telemetry, m)?)?;
    m.add_function(wrap_pyfunction!(set_pipeline_telemetry_origin, m)?)?;
    m.add_function(wrap_pyfunction!(take_pipeline_telemetry, m)?)?;
    m.add_function(wrap_pyfunction!(set_gpu_shader_coverage, m)?)?;
    m.add_function(wrap_pyfunction!(take_gpu_shader_coverage, m)?)?;
    Ok(())
}
