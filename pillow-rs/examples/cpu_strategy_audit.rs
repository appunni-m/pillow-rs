//! Audit CPU operation declarations and contextual selection.
#![allow(unused_crate_dependencies)]

use pillow_rs::{
    Architecture, Backend, ExecutionContext, Image, Mode, ModeSupport, OperationId,
    OperationModeRoute, PaletteKnowledge, PipelineOp, RequestFacts, StrategyGuard, StrategyInputs,
    SupportAssessment,
};
use std::sync::Arc;

// VERIFY: source=reviewed@2027-01-02/fused-strategy-receipts; parity=pending; benchmark=n/a
fn audit_thumbnail_fusion() -> Result<(), String> {
    let context = ExecutionContext::new(Backend::Cpu, Architecture::Default);
    let mut image = Image::new(1024, 768, Mode::ImageRgb8, (0, 0, 0, 255))
        .map_err(|error| error.to_string())?;
    image
        .putpixel(2, 3, 4, 5, 6, 255)
        .map_err(|error| error.to_string())?;
    image
        .putpixel(4, 5, 7, 8, 9, 255)
        .map_err(|error| error.to_string())?;
    image = image
        .use_backend(Backend::Cpu)
        .with_execution_context(context);
    image
        .thumbnail((256, 192), None)
        .map_err(|error| error.to_string())?;
    Backend::set_pipeline_telemetry_enabled(true);
    let _ = Backend::take_pipeline_operation_telemetry();
    let actual = image.materialize().map_err(|error| error.to_string())?;
    let receipts = Backend::take_pipeline_operation_telemetry();
    Backend::set_pipeline_telemetry_enabled(false);
    let mut reference = Image::new(1024, 768, Mode::ImageRgb8, (0, 0, 0, 255))
        .map_err(|error| error.to_string())?;
    reference
        .putpixel(2, 3, 4, 5, 6, 255)
        .map_err(|error| error.to_string())?;
    reference
        .putpixel(4, 5, 7, 8, 9, 255)
        .map_err(|error| error.to_string())?;
    let pixels = reference.materialize().map_err(|error| error.to_string())?;
    let mut reference = Image::frombytes(Mode::ImageRgb8, (1024, 768), pixels.as_bytes())
        .map_err(|error| error.to_string())?
        .with_execution_context(context);
    reference
        .thumbnail((256, 192), None)
        .map_err(|error| error.to_string())?;
    let expected = reference.materialize().map_err(|error| error.to_string())?;
    if actual.as_bytes() != expected.as_bytes() || receipts.len() != 3 {
        return Err(format!(
            "RGB thumbnail fusion output or receipt count differs: {receipts:?}"
        ));
    }
    let operations: Vec<_> = receipts.iter().map(|receipt| receipt.operation).collect();
    let selections: Vec<_> = receipts[2]
        .strategy_selections
        .iter()
        .map(|s| s.operation)
        .collect();
    if operations != ["PutPixel", "PutPixel", "Thumbnail"]
        || !receipts[0].strategy_selections.is_empty()
        || !receipts[1].strategy_selections.is_empty()
        || selections
            != [
                OperationId::Thumbnail,
                OperationId::Reduce,
                OperationId::ResizeBoxed,
            ]
    {
        return Err(format!(
            "RGB thumbnail fusion misattributed strategies: {receipts:?}"
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/chops-fusion-attribution; parity=pass@2027-01-02/native-strategy-audit; benchmark=pending
fn audit_chops_fusion() -> Result<(), String> {
    for architecture in [
        Architecture::Default,
        Architecture::Neon,
        Architecture::Sse2,
    ] {
        audit_chops_fusion_architecture(architecture)?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/chops-fusion-attribution; parity=pass@2027-01-02/native-strategy-audit; benchmark=pending
fn audit_chops_fusion_architecture(architecture: Architecture) -> Result<(), String> {
    let context = ExecutionContext::new(Backend::Cpu, architecture);
    let bytes: Vec<u8> = (0..33 * 17 * 3).map(|i| (i * 37 + 11) as u8).collect();
    let image = Image::frombytes(Mode::ImageRgb8, (33, 17), &bytes)
        .map_err(|error| error.to_string())?
        .use_backend(Backend::Cpu)
        .with_execution_context(context);
    let other = Arc::new(
        Image::new(33, 17, Mode::ImageRgb8, (19, 59, 97, 255))
            .map_err(|error| error.to_string())?,
    );
    let multiplied = Image::push_op(
        &image,
        PipelineOp::Multiply {
            other: Arc::clone(&other),
        },
    );
    let fused = Image::push_op(
        &multiplied,
        PipelineOp::Screen {
            other: Arc::clone(&other),
        },
    );
    Backend::set_pipeline_telemetry_enabled(true);
    let _ = Backend::take_pipeline_operation_telemetry();
    let actual = fused.materialize().map_err(|error| error.to_string())?;
    let receipts = Backend::take_pipeline_operation_telemetry();
    Backend::set_pipeline_telemetry_enabled(false);
    let pixels = multiplied
        .materialize()
        .map_err(|error| error.to_string())?;
    let intermediate = Image::frombytes(Mode::ImageRgb8, (33, 17), pixels.as_bytes())
        .map_err(|error| error.to_string())?
        .with_execution_context(context);
    let reference = Image::push_op(&intermediate, PipelineOp::Screen { other });
    let expected = reference.materialize().map_err(|error| error.to_string())?;
    if actual.as_bytes() != expected.as_bytes() || receipts.len() != 2 {
        return Err(format!(
            "Chops fusion output or receipts differ: {receipts:?}"
        ));
    }
    let first = &receipts[0];
    let last = &receipts[1];
    if first.operation != "Multiply"
        || !first.strategy_selections.is_empty()
        || first.vector_block_count != 0
        || first.scalar_tail_count != 0
        || last.operation != "Screen"
        || last.strategy_selections.len() != 1
        || last.strategy_selections[0].operation != OperationId::ChopsScreen
    {
        return Err(format!("Chops fusion misattributed work: {receipts:?}"));
    }
    let vector = last.strategy_selections[0].architecture != Architecture::Default;
    if vector
        && (last.vector_block_count != 33 * 17 * 3 / 16
            || last.scalar_tail_count != 33 * 17 * 3 % 16
            || last.path != "vector")
    {
        return Err(format!("Chops fusion omitted vector work: {receipts:?}"));
    }
    if !vector && (last.vector_block_count != 0 || last.scalar_tail_count != 0) {
        return Err(format!(
            "Chops fusion reported unused vector work: {receipts:?}"
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-01/strategy-audit-route; parity=n/a; benchmark=n/a
fn owns_selection(
    operation: OperationId,
    mode: Mode,
    selected: OperationId,
    selected_mode: Mode,
) -> bool {
    if selected_mode != mode {
        return false;
    }
    if selected == operation {
        return true;
    }
    match operation.support().route_for_mode(mode) {
        OperationModeRoute::ComposedFallback {
            prepared_support: ModeSupport::Supported { default, .. },
            ..
        } => default.id.operation == selected && default.id.mode == selected_mode,
        _ => false,
    }
}

// VERIFY: source=reviewed@2027-01-01/strategy-audit-declaration; parity=n/a; benchmark=n/a
fn audit_declaration(
    operation: OperationId,
    mode: Mode,
    counts: &mut [usize; 6],
) -> Result<(), String> {
    match operation.support().for_mode(mode) {
        ModeSupport::Rejected { mode: rejected, .. } => {
            if rejected != mode {
                return Err(format!("{operation:?} {mode:?} rejects {rejected:?}"));
            }
            counts[0] += 1;
        }
        ModeSupport::Supported {
            default,
            architectures,
            ..
        } => {
            if !owns_selection(operation, mode, default.id.operation, default.id.mode)
                || default.id.backend != Backend::Cpu
                || default.id.architecture != Architecture::Default
                || !default.compiled
            {
                return Err(format!(
                    "{operation:?} {mode:?} has invalid default {default:?}"
                ));
            }
            counts[1] += 1;
            for implementation in architectures {
                if implementation.id.operation != default.id.operation
                    || implementation.id.mode != mode
                    || implementation.id.backend != Backend::Cpu
                    || implementation.id.architecture == Architecture::Default
                {
                    return Err(format!(
                        "{operation:?} {mode:?} has invalid {implementation:?}"
                    ));
                }
                counts[2] += 1;
            }
        }
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-01/strategy-audit-availability; parity=n/a; benchmark=n/a
fn has_unconditional_exact_strategy(mode: ModeSupport, context: ExecutionContext) -> bool {
    let ModeSupport::Supported { architectures, .. } = mode else {
        return false;
    };
    architectures.iter().any(|implementation| {
        implementation.id.architecture == context.architecture()
            && implementation.compiled
            && implementation.guard == StrategyGuard::Always
            && context.permits_architecture(context.architecture())
            && context.supports_architecture(context.architecture())
            && implementation
                .requires
                .iter()
                .all(|&required| context.supports_architecture(required))
    })
}

// VERIFY: source=reviewed@2027-01-01/strategy-audit-exact; parity=pending; benchmark=pending
fn audit_selection(
    operation: OperationId,
    mode: Mode,
    architecture: Architecture,
    width: u32,
    counts: &mut [usize; 6],
    matrix: bool,
) -> Result<(), String> {
    let context = ExecutionContext::new(Backend::Cpu, architecture);
    let input = StrategyInputs {
        width,
        height: 3,
        byte_len: None,
        palette: PaletteKnowledge::Unknown,
        request: RequestFacts::Unspecified,
    };
    let assessment = operation
        .support()
        .for_mode(mode)
        .assess(&context, input)
        .map_err(|error| {
            format!("{operation:?} {mode:?} {architecture:?} width={width}: {error}")
        })?;
    match assessment {
        SupportAssessment::Ready(selection) => {
            let id = selection.implementation;
            if !owns_selection(operation, mode, id.operation, id.mode)
                || id.backend != Backend::Cpu
                || !context.permits_architecture(id.architecture)
                || !context.supports_architecture(id.architecture)
            {
                return Err(format!(
                    "{operation:?} {mode:?} {architecture:?} selected {selection:?}"
                ));
            }
            let ModeSupport::Supported {
                default,
                architectures,
                ..
            } = operation.support().for_mode(mode)
            else {
                return Err(format!("{operation:?} {mode:?} selected a rejected mode"));
            };
            let declared = std::iter::once(&default)
                .chain(architectures)
                .any(|implementation| {
                    implementation.id == id
                        && implementation.compiled
                        && implementation.guard == selection.guard
                        && implementation
                            .requires
                            .iter()
                            .all(|&required| context.supports_architecture(required))
                });
            if !declared {
                return Err(format!(
                    "{operation:?} {mode:?} selected an undeclared implementation"
                ));
            }
            // An unconditional, available exact strategy must win over every
            // baseline or narrower fallback, even when both are declared.
            let exact_available =
                has_unconditional_exact_strategy(operation.support().for_mode(mode), context);
            if exact_available && id.architecture != architecture {
                return Err(format!(
                    "{operation:?} {mode:?} {architecture:?} skipped an available exact strategy"
                ));
            }
            if id.architecture == architecture && selection.fallback.is_some() {
                return Err(format!(
                    "{operation:?} {mode:?} selected its request with a fallback"
                ));
            }
            if architecture != Architecture::Default
                && id.architecture != architecture
                && selection.fallback.is_none()
            {
                return Err(format!(
                    "{operation:?} {mode:?} omitted its fallback reason"
                ));
            }
            counts[3] += 1;
        }
        SupportAssessment::Deferred { .. } => counts[4] += 1,
        SupportAssessment::Rejected { .. } => counts[5] += 1,
    }
    if matrix {
        println!("assessment\t{operation:?}\t{mode:?}\t{architecture:?}\t{width}\t{assessment:?}");
    }
    Ok(())
}

// VERIFY: source=reviewed@2027-01-02/fused-strategy-audit; parity=pending; benchmark=pending
fn main() -> Result<(), String> {
    audit_thumbnail_fusion()?;
    audit_chops_fusion()?;
    let mut counts = [0usize; 6];
    let matrix = std::env::args().any(|argument| argument == "--matrix");
    for &operation in OperationId::ALL {
        let support = operation.support();
        if support.operation != operation {
            return Err(format!("{operation:?} is bound to {:?}", support.operation));
        }
        for mode in Mode::ALL {
            audit_declaration(operation, mode, &mut counts)?;
            if matrix {
                println!(
                    "declaration\t{operation:?}\t{mode:?}\t{:?}\t{:?}",
                    support.for_mode(mode),
                    support.route_for_mode(mode)
                );
            }
            for architecture in Architecture::ALL {
                for width in [1, 7, 8, 15, 16, 17, 63, 64, 65] {
                    audit_selection(operation, mode, architecture, width, &mut counts, matrix)?;
                }
            }
        }
    }
    println!(
        "operations={} modes={} supported={} rejected={} specializations={} ready={} deferred={} assessed_rejections={}",
        OperationId::ALL.len(),
        Mode::ALL.len(),
        counts[1],
        counts[0],
        counts[2],
        counts[3],
        counts[4],
        counts[5]
    );
    Ok(())
}
