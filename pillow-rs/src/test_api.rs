//! Test-build-only controls and reports for deterministic target contracts.

use crate::error::PilError;
use crate::pipeline::PipelineOp;
use std::collections::BTreeMap;

/// Check the unfiltered CPU declarations used by support reporting and admission.
// VERIFY: source=reviewed@2027-01-02/declaration-audit; parity=pending; benchmark=n/a
pub fn audit_cpu_strategy_declarations() -> Result<usize, PilError> {
    use crate::compute::OperationId;
    use crate::raster::Mode;

    let mut count = 0;
    let mut failures = Vec::new();
    for &operation in OperationId::ALL {
        let support = operation.support();
        if support.operation != operation {
            failures.push(format!(
                "{operation:?} owns {:?} support",
                support.operation
            ));
        }
        for mode in Mode::ALL {
            if let Err(error) = audit_operation_mode(operation, mode) {
                failures.push(error.to_string());
            }
            count += 1;
        }
    }
    if !failures.is_empty() {
        return Err(PilError::InternalError(failures.join("\n")));
    }
    Ok(count)
}

// VERIFY: source=reviewed@2027-01-02/wrapper-path-audit; parity=pending; benchmark=pending
fn audit_operation_mode(
    operation: crate::compute::OperationId,
    mode: crate::raster::Mode,
) -> Result<(), PilError> {
    use crate::compute::{ModeSupport, OperationModeRoute, OperationRoutePath};
    use crate::raster::Mode;

    let support = operation.support();
    let route = support.route_for_mode(mode);
    for path in route.paths() {
        let (child, override_support) = match *path {
            OperationRoutePath::EagerCpuChild { operation, .. }
            | OperationRoutePath::PipelineChild(operation)
            | OperationRoutePath::PipelineChildrenPerBand(operation) => (operation, None),
            OperationRoutePath::ConditionalPipelineChild {
                operation, support, ..
            } => (operation, support),
            OperationRoutePath::IdentityCopy
            | OperationRoutePath::PalettePreservingCopy
            | OperationRoutePath::SharedBufferIdentity { .. } => continue,
        };
        if child != operation && !support.composed_operations().contains(&child) {
            return Err(PilError::InternalError(format!(
                "{operation:?}/{mode:?} undeclared path child {child:?}"
            )));
        }
        if let Some(declaration) = override_support {
            audit_mode_support(child, mode, declaration)?;
        }
    }
    let (owner, source) = match route {
        OperationModeRoute::ComposedFallback {
            mode, operations, ..
        } => {
            let child = match route.prepared_support() {
                ModeSupport::Supported { default, .. } => default.id.operation,
                ModeSupport::Rejected { .. } => operation,
            };
            if child != operation
                && !operations.contains(&child)
                && !support.composed_operations().contains(&child)
            {
                return Err(PilError::InternalError(format!(
                    "{operation:?}/{mode:?} undeclared child {child:?}"
                )));
            }
            (child, mode)
        }
        OperationModeRoute::WrapperOwned { mode, .. } => (operation, mode),
        OperationModeRoute::Prepared { .. } => (operation, mode),
    };
    if source != mode {
        return Err(PilError::InternalError(format!(
            "{operation:?}/{mode:?} route names {source:?}"
        )));
    }
    audit_mode_support(owner, mode, route.prepared_support())?;
    let mut composition_failures = Vec::new();
    for target in Mode::ALL {
        if let Some(declaration) = support.mode_support_for_target(mode, target) {
            audit_mode_support(owner, mode, declaration)?;
        }
        if operation == crate::compute::OperationId::Convert
            && let Err(error) = audit_convert_composition(mode, target)
        {
            composition_failures.push(error.to_string());
        }
    }
    if !composition_failures.is_empty() {
        return Err(PilError::InternalError(composition_failures.join("\n")));
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/convert-composition-audit; parity=pending; benchmark=n/a
fn audit_convert_composition(
    source: crate::raster::Mode,
    target: crate::raster::Mode,
) -> Result<(), PilError> {
    use crate::compute::OperationId;
    use crate::compute::registry::support::{OperationRouteOutcome, RequestFacts};

    let support = OperationId::Convert.support();
    for adaptive_palette in [false, true] {
        let request = RequestFacts::ConvertTarget {
            target_mode: target,
            no_dither: false,
            adaptive_palette,
        };
        let Some(composition) = support.target_composition_for_request(source, target, request)
        else {
            continue;
        };
        if composition.source_mode != source || composition.target_mode != target {
            return Err(PilError::InternalError(format!(
                "Convert/{source:?}->{target:?} has mismatched composition identities"
            )));
        }
        if matches!(composition.outcome, OperationRouteOutcome::Produces) {
            audit_convert_transitions(source, target, composition.transitions)?;
        } else if !composition.transitions.is_empty() {
            return Err(PilError::InternalError(format!(
                "Convert/{source:?}->{target:?} rejects with executable children"
            )));
        }
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/convert-composition-audit; parity=pending; benchmark=n/a
fn audit_convert_transitions(
    source: crate::raster::Mode,
    target: crate::raster::Mode,
    transitions: &[crate::compute::OperationModeTransition],
) -> Result<(), PilError> {
    use crate::compute::{OperationId, OperationTransitionSource};

    let mut previous = None;
    for transition in transitions {
        let input = match transition.source {
            OperationTransitionSource::Input => source,
            OperationTransitionSource::Previous => previous.ok_or_else(|| {
                PilError::InternalError(format!(
                    "Convert/{source:?}->{target:?} has no prior output"
                ))
            })?,
        };
        let child = transition.operation;
        if child != OperationId::Convert
            && !OperationId::Convert
                .support()
                .composed_operations()
                .contains(&child)
        {
            return Err(PilError::InternalError(format!(
                "Convert/{source:?}->{target:?} has undeclared child {child:?}"
            )));
        }
        // Merge's strategy is selected by the output mode; its input is a set
        // of bands, including the alpha extracted from the original image.
        let supported = if child == OperationId::Merge {
            child
                .support()
                .for_mode(transition.target)
                .scope()
                .is_some()
        } else {
            child
                .support()
                .scope_for_target(input, transition.target)
                .is_some()
        };
        if !supported {
            return Err(PilError::InternalError(format!(
                "Convert/{source:?}->{target:?} cannot execute {child:?}/{input:?}->{:?}",
                transition.target
            )));
        }
        previous = Some(transition.target);
    }
    if previous != Some(target) {
        return Err(PilError::InternalError(format!(
            "Convert/{source:?}->{target:?} ends at {previous:?}"
        )));
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/declaration-audit; parity=pending; benchmark=n/a
fn audit_mode_support(
    operation: crate::compute::OperationId,
    mode: crate::raster::Mode,
    support: crate::compute::ModeSupport,
) -> Result<(), PilError> {
    use crate::compute::{Architecture, Backend, ModeSupport, StrategyGuard};
    let (default, architectures) = match support {
        ModeSupport::Rejected { mode: rejected, .. } if rejected != mode => {
            return Err(PilError::InternalError(format!(
                "{operation:?}/{mode:?} rejects {rejected:?}"
            )));
        }
        ModeSupport::Rejected { .. } => return Ok(()),
        ModeSupport::Supported {
            default,
            architectures,
            ..
        } => (default, architectures),
    };
    let id = default.id;
    if id.operation != operation
        || id.mode != mode
        || id.backend != Backend::Cpu
        || id.architecture != Architecture::Default
        || !default.compiled
        || !default.requires.is_empty()
        || default.guard != StrategyGuard::Always
    {
        return Err(PilError::InternalError(format!(
            "{operation:?}/{mode:?} invalid default {default:?}"
        )));
    }
    for (index, implementation) in architectures.iter().enumerate() {
        let id = implementation.id;
        if id.operation != operation
            || id.mode != mode
            || id.backend != Backend::Cpu
            || id.architecture == Architecture::Default
            || architectures[..index].iter().any(|previous| {
                previous.id.architecture == id.architecture
                    && previous.guard == implementation.guard
                    && previous.requires == implementation.requires
            })
        {
            return Err(PilError::InternalError(format!(
                "{operation:?}/{mode:?} invalid specialization {implementation:?}"
            )));
        }
    }
    Ok(())
}

/// Select the CPU architecture injected into routed operations in this thread.
///
/// This test-only hook lets the parity runner request declared strategies
/// without adding a runtime architecture override to the library API.
pub fn set_cpu_architecture(architecture: crate::compute::Architecture) {
    crate::compute::set_test_cpu_architecture(architecture);
}

/// Arm the allow-listed deterministic GPU batch fault for the next executor.
pub fn arm_fault(point: &str) -> Result<(), String> {
    match point {
        "gpu_batch.admission.device_failure" => {
            #[cfg(feature = "gpu")]
            {
                crate::compute::arm_gpu_batch_admission_failure();
                Ok(())
            }
            #[cfg(not(feature = "gpu"))]
            {
                Err("GPU batch fault requires the gpu feature".into())
            }
        }
        _ => Err(format!("unknown migration parity fault point: {point}")),
    }
}

/// Clear an armed fault before the next fixture-driven workflow.
pub fn clear_fault() {
    #[cfg(feature = "gpu")]
    crate::compute::clear_gpu_batch_test_fault();
}

/// Public executor capability summary for one registered operation.
#[cfg(feature = "test-api")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendSupportEntry {
    /// CPU mode/architecture strategy entry marker.
    pub cpu_fn: Option<()>,
    /// GPU shader name when the operation has a shader.
    pub gpu_shader: Option<&'static str>,
    /// GPU shader source marker.
    pub gpu_source: Option<()>,
}

/// Returns the backend capability registry as explicit public summary data.
#[cfg(feature = "test-api")]
pub fn backend_support_registry() -> Result<BTreeMap<&'static str, BackendSupportEntry>, PilError> {
    Ok(crate::compute::registry::registry()?
        .iter()
        .map(|(name, entry)| {
            (
                *name,
                BackendSupportEntry {
                    cpu_fn: entry.cpu_fn.map(|_| ()),
                    gpu_shader: {
                        #[cfg(feature = "gpu")]
                        {
                            entry.gpu_shader
                        }
                        #[cfg(not(feature = "gpu"))]
                        {
                            None
                        }
                    },
                    gpu_source: {
                        #[cfg(feature = "gpu")]
                        {
                            entry.gpu_source.map(|_| ())
                        }
                        #[cfg(not(feature = "gpu"))]
                        {
                            None
                        }
                    },
                },
            )
        })
        .collect())
}

/// Returns whether CPU declares support for a pipeline operation.
#[cfg(feature = "test-api")]
pub fn backend_cpu_supports(op: &PipelineOp) -> Result<bool, PilError> {
    crate::compute::registry::cpu_supports(op)
}

/// Returns whether the legacy SIMD request alias has a CPU operation entry.
#[cfg(feature = "test-api")]
pub fn backend_simd_supports(op: &PipelineOp) -> Result<bool, PilError> {
    crate::compute::registry::cpu_supports(op)
}

/// Returns whether GPU declares support for a pipeline operation.
#[cfg(feature = "test-api")]
pub fn backend_gpu_supports(op: &PipelineOp) -> Result<bool, PilError> {
    #[cfg(feature = "gpu")]
    {
        crate::compute::registry::gpu_supports(op)
    }
    #[cfg(not(feature = "gpu"))]
    {
        let _ = op;
        Ok(false)
    }
}

/// Returns the backend support matrix as deterministic pretty JSON.
#[cfg(feature = "test-api")]
pub fn backend_support_matrix_json() -> Result<String, PilError> {
    let registry = backend_support_registry()?;
    let operations = registry
        .iter()
        .map(|(name, entry)| {
            format!(
                "{{\"operation\":\"{name}\",\"cpu\":{},\"gpu_shader\":{}}}",
                entry.cpu_fn.is_some(),
                entry.gpu_shader.is_some()
            )
        })
        .collect::<Vec<_>>();
    let counts = backend_support_matrix_counts(&registry);

    let operations_json = operations
        .iter()
        .map(|entry| entry.to_string())
        .collect::<Vec<_>>()
        .join(",\n    ");

    Ok(format!(
        concat!(
            "{{\n",
            "  \"totals\": {{\n",
            "    \"operations\": {operations},\n",
            "    \"cpu\": {cpu},\n",
            "    \"gpu_shader\": {gpu_shader}\n",
            "  }},\n",
            "  \"operations\": [\n",
            "    {operations_json}\n",
            "  ]\n",
            "}}"
        ),
        operations = registry.len(),
        cpu = counts.cpu,
        gpu_shader = counts.gpu_shader,
        operations_json = operations_json
    ))
}

#[cfg(feature = "test-api")]
struct BackendSupportMatrixCounts {
    cpu: usize,
    gpu_shader: usize,
}

#[cfg(feature = "test-api")]
fn backend_support_matrix_counts(
    registry: &BTreeMap<&'static str, BackendSupportEntry>,
) -> BackendSupportMatrixCounts {
    let cpu = registry
        .values()
        .filter(|entry| entry.cpu_fn.is_some())
        .count();
    let gpu_shader = registry
        .values()
        .filter(|entry| entry.gpu_shader.is_some())
        .count();

    BackendSupportMatrixCounts { cpu, gpu_shader }
}
