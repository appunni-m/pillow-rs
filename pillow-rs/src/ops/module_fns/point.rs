//! Pillow point/eval operations and their host-neutral input contract.

use crate::checked_dims::{try_copy_slice, try_repeat_slice, try_vec_with_capacity};
use crate::compute::pool_cpu::ops::eval::helpers::scalar_point as scalar;
use crate::compute::{Backend, ExecutionContext, PipelineOperationTelemetryCapture};
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::Mode;

/// Validates the table shape before a host converts its numeric entries.
/// Callable tables are expanded across the source bands by Pillow.
///
/// # Errors
/// Returns a value error when the expanded table has an invalid length.
// VERIFY: source=reviewed@2027-01-01/point-lut-preflight; parity=pending; benchmark=n/a
pub fn validate_point_lut_length(
    source: Mode,
    target: Option<Mode>,
    entries: usize,
    callable: bool,
) -> Result<(), PilError> {
    let entries = if callable {
        entries
            .checked_mul(source.pillow_band_count())
            .ok_or_else(|| PilError::ValueError("wrong number of lut entries".into()))?
    } else {
        entries
    };
    crate::compute::pool_cpu::ops::eval::ops::validate_point_mode_lut(
        source,
        target.unwrap_or(source),
        entries,
    )
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
fn exact_mode(image: &Image) -> Result<Mode, PilError> {
    image.mode_identity()
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
fn cpu_point_context(
    image: &Image,
    injected: Option<ExecutionContext>,
) -> Result<(Option<Backend>, ExecutionContext), PilError> {
    // PointScalar, PointFloat, and PointModeOutput are CPU-owned. A SIMD
    // request is resolved by the injected context to CPU plus the detected
    // architecture; GPU requests use the CPU fallback until GPU point
    // strategies are declared.
    match injected {
        Some(context) => Ok((Some(context.backend()), context)),
        None => image.cpu_arch_execution_route(),
    }
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn execute_scalar_point<F>(
    image: &Image,
    operation: &'static str,
    injected: Option<ExecutionContext>,
    execute: F,
) -> Result<Image, PilError>
where
    F: FnOnce(scalar::PreparedScalarPoint) -> Result<crate::raster::DynamicImage, PilError>,
{
    let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
    let declared_mode = image.known_mode_identity();
    let input = image.materialize()?;
    let mode = input.mode();
    if declared_mode.is_some_and(|declared| declared != mode) {
        return Err(PilError::InternalError(
            "scalar point mode did not match its DynamicImage variant".into(),
        ));
    }
    let (requested_backend, context) = cpu_point_context(image, injected)?;
    let prepared = scalar::prepare(input, &context)?;
    operation_receipts.capture();
    let selection = prepared.selection();
    let output_mode = mode;
    if !Backend::pipeline_telemetry_enabled() {
        return image.from_derived_dynamic_with_mode(execute(prepared)?, output_mode);
    }

    let telemetry =
        crate::compute::begin_eager_cpu_operation_telemetry(operation, requested_backend);
    operation_receipts.restore();
    match execute(prepared) {
        Ok(output) => {
            let output_len = output.as_bytes().len();
            match image.from_derived_dynamic_with_mode(output, output_mode) {
                Ok(result) => {
                    crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                        telemetry, output_len, operation, selection,
                    );
                    Ok(result)
                }
                Err(error) => {
                    crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
                    Err(error)
                }
            }
        }
        Err(error) => {
            crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
            Err(error)
        }
    }
}

// VERIFY: source=reviewed@2027-01-01/point-review; parity=pending; benchmark=pending
fn execute_float_point(
    image: &Image,
    lut: &[f64],
    injected: Option<ExecutionContext>,
) -> Result<Image, PilError> {
    let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
    let declared_mode = image.known_mode_identity();
    // Pillow's Image.point loads before source-mode and LUT validation.
    let input = image.materialized_shared()?;
    let mode = input.mode();
    if declared_mode.is_some_and(|declared| declared != mode) {
        return Err(PilError::InternalError(
            "point float source mode did not match its DynamicImage variant".into(),
        ));
    }
    let (requested_backend, context) = cpu_point_context(image, injected)?;
    crate::compute::pool_cpu::ops::eval::ops::validate_float_lut_length(lut)?;
    if mode == Mode::ImageF32 {
        return Err(PilError::ValueError(
            "point operation not supported for this mode".into(),
        ));
    }
    operation_receipts.capture();
    let execute = || {
        crate::compute::pool_cpu::ops::eval::ops::execute_float(input.as_ref(), mode, lut, &context)
            .and_then(|(output, selection)| {
                if output.mode() != Mode::ImageF32 {
                    return Err(PilError::InternalError(
                        "PointFloat strategy returned a non-F raster".into(),
                    ));
                }
                let output_bytes = output.as_bytes().len();
                image
                    .from_point_dynamic(output)
                    .map(|image| (image, output_bytes, selection))
            })
    };
    if !Backend::pipeline_telemetry_enabled() {
        return execute().map(|(image, _, _)| image);
    }

    let telemetry =
        crate::compute::begin_eager_cpu_operation_telemetry("PointFloat", requested_backend);
    operation_receipts.restore();
    match execute() {
        Ok((image, output_bytes, selection)) => {
            crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                telemetry,
                output_bytes,
                "PointFloat",
                selection,
            );
            Ok(image)
        }
        Err(error) => {
            crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
            Err(error)
        }
    }
}

// VERIFY: source=reviewed@2027-01-01/point-i32; parity=pending; benchmark=pending
fn execute_mode_point(
    image: &Image,
    target: Mode,
    lut: &[u8],
    injected: Option<ExecutionContext>,
) -> Result<Image, PilError> {
    execute_mode_point_with(image, target, injected, |input, context| {
        crate::compute::pool_cpu::ops::eval::ops::execute_point_mode_output(
            input, target, lut, context,
        )
    })
}

// VERIFY: source=reviewed@2027-01-01/point-i32; parity=pending; benchmark=pending
fn execute_mode_point_with<F>(
    image: &Image,
    target: Mode,
    injected: Option<ExecutionContext>,
    execute_strategy: F,
) -> Result<Image, PilError>
where
    F: FnOnce(
        &crate::raster::DynamicImage,
        &ExecutionContext,
    ) -> Result<
        (
            crate::raster::DynamicImage,
            crate::compute::registry::support::StrategySelection,
        ),
        PilError,
    >,
{
    let mut operation_receipts = PipelineOperationTelemetryCapture::begin();
    let declared_mode = image.known_mode_identity();
    let input = image.materialized_shared()?;
    let mode = input.mode();
    if declared_mode.is_some_and(|declared| declared != mode) {
        return Err(PilError::InternalError(
            "point output source mode did not match its DynamicImage variant".into(),
        ));
    }
    // Resolve the actual source mode before preparing its CPU execution route.
    let (requested_backend, context) = cpu_point_context(image, injected)?;
    operation_receipts.capture();
    let execute = || {
        execute_strategy(input.as_ref(), &context).and_then(|(output, selection)| {
            if output.mode() != target {
                return Err(PilError::InternalError(
                    "PointModeOutput strategy returned a raster with the wrong mode".into(),
                ));
            }
            let output_bytes = output.as_bytes().len();
            image
                .from_point_dynamic(output)
                .map(|image| (image, output_bytes, selection))
        })
    };
    if !Backend::pipeline_telemetry_enabled() {
        return execute().map(|(image, _, _)| image);
    }

    let telemetry =
        crate::compute::begin_eager_cpu_operation_telemetry("PointModeOutput", requested_backend);
    operation_receipts.restore();
    match execute() {
        Ok((image, output_bytes, selection)) => {
            crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                telemetry,
                output_bytes,
                "PointModeOutput",
                selection,
            );
            Ok(image)
        }
        Err(error) => {
            crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
            Err(error)
        }
    }
}

/// Applies a signed Point table to a single-band byte image, producing I mode.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
pub fn eval_point_i32(
    image: &Image,
    lut: &[i32],
    context: Option<ExecutionContext>,
) -> Result<Image, PilError> {
    execute_mode_point_with(image, Mode::ImageI32, context, |input, context| {
        crate::compute::pool_cpu::ops::eval::ops::execute_point_i32_output(input, lut, context)
    })
}

/// Host-neutral input classification for the callable form of `Image.eval`.
#[derive(Debug, Clone, Copy)]
pub enum EvalInputKind {
    /// A Python string, which Pillow rejects with its legacy callable error.
    String,
    /// Any non-string value; callable validation remains host-owned.
    Other,
}

/// Validates the host-independent part of `Image.eval` input handling.
// VERIFY: source=reviewed@2026-11-15; parity=pending; benchmark=n/a
pub fn validate_eval_input(kind: EvalInputKind) -> Result<(), PilError> {
    if matches!(kind, EvalInputKind::String) {
        return Err(PilError::TypeError(
            "type str doesn't define __round__ method".into(),
        ));
    }
    Ok(())
}

/// Applies a lookup table to each pixel.
///
/// `lut` is copied into the lazy operation and interpreted by the point/eval
/// backend according to the image mode.
///
/// # Errors
///
/// Currently returns `Ok(Image)`; LUT length validation is handled by pipeline
/// execution.
// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
pub fn eval(image: &Image, lut: &[u8]) -> Result<Image, PilError> {
    Ok(Image::push_op(
        image,
        PipelineOp::Eval {
            lut: lut.to_vec().into(),
        },
    ))
}

/// Applies a lookup table, expanding a single-band table across bands.
///
/// A 256-entry `lut` is replicated `n_bands` times. A table already sized to
/// `256 * n_bands` is used as-is.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when `n_bands` is outside `1..=4` or `lut`
/// has neither 256 nor `256 * n_bands` entries.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub fn eval_replicated(image: &Image, lut: &[u8], n_bands: usize) -> Result<Image, PilError> {
    if n_bands == 0 || n_bands > 4 {
        return Err(PilError::ValueError("invalid band count".into()));
    }
    let expected = 256 * n_bands;
    if lut.len() == expected {
        return eval(image, lut);
    }
    if lut.len() != 256 {
        return Err(PilError::ValueError(format!(
            "wrong number of lut entries: expected {} or {} got {}",
            256,
            expected,
            lut.len()
        )));
    }
    let mut replicated = try_vec_with_capacity(expected)?;
    for _ in 0..n_bands {
        replicated.extend_from_slice(lut);
    }
    eval(image, &replicated)
}

/// Applies a single-band lookup table to every band in `image`.
///
/// The image mode determines the band count. Bindings should use this entry
/// point instead of deriving semantic image information in the host language.
///
/// # Errors
///
/// Returns an image/materialization error when the band count cannot be read,
/// or [`PilError::ValueError`] when `lut` is not a valid single-band or
/// already-expanded table.
// VERIFY: source=reviewed@2026-11-15; parity=pending; benchmark=pending
pub fn eval_replicated_for_image(image: &Image, lut: &[u8]) -> Result<Image, PilError> {
    let n_bands = exact_mode(image)?.pillow_band_count();
    eval_replicated(image, lut, n_bands)
}

/// Applies an image-sized byte LUT while retaining a composed caller's route.
// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub fn eval_replicated_for_image_with_execution_context(
    image: &Image,
    lut: &[u8],
    context: ExecutionContext,
) -> Result<Image, PilError> {
    let n_bands = exact_mode(image)?.pillow_band_count();
    let result = eval_replicated(image, lut, n_bands)?;
    Ok(result.with_execution_context(context))
}

/// Builds and applies a callable lookup table using the image's band count.
///
/// Keeping band discovery and LUT replication here means bindings only adapt
/// their host callback to the core callback contract. The callable path uses
/// the same expanded-table representation as Pillow's multiband point path.
// VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=pending
pub fn eval_callable<F>(image: &Image, callback: F) -> Result<Image, PilError>
where
    F: FnMut(u32) -> Result<i32, PilError>,
{
    // Keep the callback table single-band here. The shared image-aware path
    // performs band discovery and replication, preserving the established
    // point/eval validation and materialization order.
    let lut = make_lut(1, callback)?;
    eval_replicated_for_image(image, &lut)
}

/// Applies an affine callable transform to native scalar images.
///
/// Pillow 13 selects this route for `I`, native-endian `I;16`, and `F`.
/// Rust also supports the same typed-u16 operation for `I;16L`, `I;16B`, and
/// `I;16N` without converting modes or sample storage. Pillow rejects those
/// three callable routes, so they are a Rust-only extension. This eager path
/// applies `value * scale + offset` in the input's native scalar domain; these
/// buffers are not represented by the byte-oriented `Eval` pipeline.
// NO_PILLOW_SUPPORT: Rust accepts callable affine transforms for I;16L/B/N.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn eval_point_transform(image: &Image, scale: f64, offset: f64) -> Result<Image, PilError> {
    execute_scalar_point(image, "PointScalar", None, |prepared| {
        scalar::execute_affine(prepared, scale, offset)
    })
}

/// Applies an affine scalar transform under a composed caller's CPU route.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn eval_point_transform_with_execution_context(
    image: &Image,
    scale: f64,
    offset: f64,
    context: ExecutionContext,
) -> Result<Image, PilError> {
    execute_scalar_point(image, "PointScalar", Some(context), |prepared| {
        scalar::execute_affine(prepared, scale, offset)
    })
}

/// Applies a host callback to each scalar sample in an integer or float image.
///
/// Unlike byte-valued point operations, scalar images do not have a bounded
/// 256-entry lookup table. The caller owns the callback; Rust owns image
/// materialization, sample decoding, and output conversion.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn eval_point_callable<F>(image: &Image, callback: F) -> Result<Image, PilError>
where
    F: FnMut(f64) -> Result<f64, PilError>,
{
    execute_scalar_point(image, "PointScalar", None, |prepared| {
        scalar::execute_callable(prepared, callback)
    })
}

/// Validates and applies a pre-expanded Pillow lookup table.
///
/// Pillow requires exactly 256 entries per image band for a non-callable LUT.
/// Keeping this validation in core ensures every ABI observes the same mode
/// semantics and error ordering.
///
/// # Errors
///
/// Returns an image/materialization error when the band count cannot be read,
/// or [`PilError::ValueError`] when the table length does not equal
/// `256 * image_band_count`.
// VERIFY: source=reviewed@2026-11-15; parity=pending; benchmark=pending
pub fn eval_validated(image: &Image, lut: &[u8]) -> Result<Image, PilError> {
    eval_validated_with_context(image, lut, None)
}

/// Applies a validated byte LUT while preserving a composed caller's context.
// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub fn eval_validated_with_execution_context(
    image: &Image,
    lut: &[u8],
    context: ExecutionContext,
) -> Result<Image, PilError> {
    eval_validated_with_context(image, lut, Some(context))
}

/// Applies Pillow's explicitly named multiband Point table layout.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub fn eval_explicit_same_mode(image: &Image, lut: &[u8], repeat: bool) -> Result<Image, PilError> {
    eval_explicit_same_mode_with_context(image, lut, repeat, None)
}

/// Applies the explicit multiband layout under an injected CPU route.
// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub fn eval_explicit_same_mode_with_execution_context(
    image: &Image,
    lut: &[u8],
    repeat: bool,
    context: ExecutionContext,
) -> Result<Image, PilError> {
    eval_explicit_same_mode_with_context(image, lut, repeat, Some(context))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn eval_explicit_same_mode_with_context(
    image: &Image,
    lut: &[u8],
    repeat: bool,
    context: Option<ExecutionContext>,
) -> Result<Image, PilError> {
    let mode = exact_mode(image)?;
    let bands = mode.pillow_band_count();
    if !matches!(bands, 2..=4)
        || mode == Mode::ImageI32
        || lut.len() != if repeat { 256 } else { 256 * bands }
    {
        return Err(PilError::ValueError("wrong number of lut entries".into()));
    }
    let expanded;
    let lut = if repeat {
        expanded = try_repeat_slice(lut, bands)?;
        expanded.as_slice()
    } else {
        lut
    };
    let mut tables = try_vec_with_capacity(256 * bands)?;
    for channel in 0..bands {
        for sample in 0..256 {
            let physical_channel = if bands == 2 && channel == 1 {
                3
            } else {
                channel
            };
            let index = sample + physical_channel * 256;
            let lane = index % 4;
            // Pillow's packed lookup leaves lanes beyond the named bands
            // undefined. Keep those entries deterministic.
            tables.push(if lane < bands && index < 256 * bands {
                lut[index / 4 + lane * 256]
            } else {
                0
            });
        }
    }
    eval_validated_with_context(image, &tables, context)
}

// VERIFY: source=reviewed@2027-01-01/point-review; parity=pending; benchmark=pending
fn eval_validated_with_context(
    image: &Image,
    lut: &[u8],
    context: Option<ExecutionContext>,
) -> Result<Image, PilError> {
    let mode = exact_mode(image)?;
    let n_bands = mode.pillow_band_count();
    let expected = 256 * n_bands;
    if lut.len() != expected {
        return Err(PilError::ValueError("wrong number of lut entries".into()));
    }
    if scalar::supports(mode) {
        // Pillow routes callable transforms for scalar images through the
        // affine path, but rejects a byte LUT before entering the Imaging
        // point kernel. Keep that public error boundary here so a scalar
        // image cannot reach the byte-oriented executor with a short table.
        return Err(PilError::ValueError(
            "point operation not supported for this mode".to_owned(),
        ));
    }
    if n_bands == 0 {
        return Err(PilError::ValueError(
            "point operation not supported for this mode".into(),
        ));
    }
    let image = Image::push_op(
        image,
        PipelineOp::Eval {
            lut: lut.to_vec().into(),
        },
    );
    Ok(match context {
        Some(context) => image.with_execution_context(context),
        None => image,
    })
}

/// Applies a floating-point LUT to Pillow's byte-valued single-band modes.
///
/// Pillow's ``Image.point(lut, "F")`` path is a public mode conversion for
/// ``1``, ``L``, and ``P`` images. It deliberately preserves fractional LUT
/// values instead of applying the byte-path rounding step. The existing
/// ``Eval`` pipeline stores byte samples, so this operation materializes an
/// explicit ``F`` image with native little-endian ``f32`` samples.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when the LUT length or source mode does
/// not match Pillow's single-band floating-output path.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn eval_float(image: &Image, lut: &[f64]) -> Result<Image, PilError> {
    execute_float_point(image, lut, None)
}

/// Applies a floating LUT under a composed caller's CPU route.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn eval_float_with_execution_context(
    image: &Image,
    lut: &[f64],
    context: ExecutionContext,
) -> Result<Image, PilError> {
    execute_float_point(image, lut, Some(context))
}

/// Applies a byte LUT through the supported Point output-mode transitions.
///
/// Single-band sources support byte output modes. The I-to-L route consumes
/// exactly 65,536 entries over the
/// signed sample's clamped lookup domain; byte routes consume 256 entries per
/// output band.
// VERIFY: source=reviewed@2026-12-13; parity=pass@cpu-full-default-current-develop-20261129-batch-03-retry-01; benchmark=pending
pub fn eval_point_mode(image: &Image, target: Mode, lut: &[u8]) -> Result<Image, PilError> {
    execute_mode_point(image, target, lut, None)
}

/// Applies a byte LUT mode transition under a composed caller's CPU route.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn eval_point_mode_with_execution_context(
    image: &Image,
    target: Mode,
    lut: &[u8],
    context: ExecutionContext,
) -> Result<Image, PilError> {
    execute_mode_point(image, target, lut, Some(context))
}

/// Applies a callable-produced single-band LUT through the mode-aware Point path.
///
/// Pillow repeats callable results across source bands before dispatch.
/// Sequence LUTs use [`eval_point_mode`] and must already have
/// their exact expanded length.
///
/// # Errors
///
/// Returns [`PilError`] for an invalid LUT length, unsupported mode or target,
/// image materialization failure, or fallible LUT-copy allocation failure.
// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub fn eval_point_mode_replicated_for_image(
    image: &Image,
    target: Mode,
    lut: &[u8],
) -> Result<Image, PilError> {
    eval_point_mode_replicated_for_image_with_context(image, target, lut, None)
}

/// Expands a callable LUT and applies it under a composed caller's CPU route.
// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub fn eval_point_mode_replicated_for_image_with_execution_context(
    image: &Image,
    target: Mode,
    lut: &[u8],
    context: ExecutionContext,
) -> Result<Image, PilError> {
    eval_point_mode_replicated_for_image_with_context(image, target, lut, Some(context))
}

// VERIFY: source=reviewed@2027-01-01/point-review; allocation=fallible; parity=pending; benchmark=pending
fn eval_point_mode_replicated_for_image_with_context(
    image: &Image,
    target: Mode,
    lut: &[u8],
    context: Option<ExecutionContext>,
) -> Result<Image, PilError> {
    if lut.len() != 256 {
        return Err(PilError::ValueError("wrong number of lut entries".into()));
    }
    let mode = exact_mode(image)?;
    let expanded = if mode == Mode::ImageI32 {
        try_copy_slice(lut)?
    } else {
        // Pillow expands a callable using the source band count before it
        // validates the requested output mode.
        try_repeat_slice(lut, mode.pillow_band_count())?
    };
    execute_mode_point(image, target, &expanded, context)
}

/// Builds a floating-point point-operation LUT from a host callback.
///
/// The callback remains in its owning runtime. Core controls the Pillow byte
/// sample order and returns the values without rounding or clamping.
// TODO(pillow-rs#3ptb): add a fallible error adapter to this generic callback
// API before its 256-entry output buffer can report allocation failure.
// VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
pub fn make_float_lut<E, F>(mut callback: F) -> Result<Vec<f64>, E>
where
    F: FnMut(u32) -> Result<f64, E>,
{
    let mut table = Vec::with_capacity(256);
    for sample in 0..256u32 {
        table.push(callback(sample)?);
    }
    Ok(table)
}

/// Builds a Pillow point/eval lookup table from a host callback.
///
/// The callback is only responsible for producing one integer result for each
/// input sample. Clamping the result to Pillow's byte range and replicating the
/// table for multiband images remain core behavior so bindings do not duplicate
/// the algorithm.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub fn make_lut<F>(n_bands: u32, mut callback: F) -> Result<Vec<u8>, PilError>
where
    F: FnMut(u32) -> Result<i32, PilError>,
{
    let mut table = try_vec_with_capacity(256)?;
    for sample in 0..256u32 {
        let value = callback(sample)?;
        table.push(value.clamp(0, 255) as u8);
    }
    if n_bands > 1 {
        let replicated_len = table
            .len()
            .checked_mul(n_bands as usize)
            .ok_or_else(|| PilError::MemoryError("point LUT size overflows".into()))?;
        let mut replicated = try_vec_with_capacity(replicated_len)?;
        for _ in 0..n_bands {
            replicated.extend_from_slice(&table);
        }
        table = replicated;
    }
    Ok(table)
}
