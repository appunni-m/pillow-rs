use super::execution::{PyExecutionContext, route_from_context, route_pending_image};
use crate::*;
use pyo3::basic::CompareOp;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::pymethods;
use pyo3::types::{PyAnyMethods, PyInt, PyList, PyListMethods, PyString, PyTuple, PyTupleMethods};

/// Probes a callable with Pillow's affine point-transform sentinel.
///
/// The callback is intentionally invoked while the GIL is held.  Only the
/// resulting scalar parameters cross into the Rust core, so the core never
/// needs to retain or call a Python object.
// VERIFY: source=reviewed@2027-01-01/point-host-transform; parity=pending; benchmark=n/a
pub(super) fn point_transform_from_python(
    input: &Bound<'_, PyAny>,
    py: Python<'_>,
) -> PyResult<(f64, f64)> {
    let transform_type = py
        .import("pillow_rs.image")?
        .getattr("ImagePointTransform")?;
    let seed = transform_type.call1((1, 0))?;
    let result = input.call1((seed,))?;
    if result.is_instance(&transform_type)? {
        let scale = result.getattr("scale")?.extract::<f64>()?;
        let offset = result.getattr("offset")?.extract::<f64>()?;
        return Ok((scale, offset));
    }
    Ok((0.0, result.extract::<f64>()?))
}

enum PointExecution {
    ScalarTransform {
        scale: f64,
        offset: f64,
    },
    FloatLut(Vec<f64>),
    IntegerLut(Vec<i32>),
    ModeLut {
        target: pillow_rs::Mode,
        lut: Vec<u8>,
    },
    ReplicatedModeLut {
        target: pillow_rs::Mode,
        lut: Vec<u8>,
    },
    ReplicatedLut(Vec<u8>),
    ValidatedLut(Vec<u8>),
    ExplicitSameModeLut {
        lut: Vec<u8>,
        repeat: bool,
    },
}

// VERIFY: source=reviewed@2027-01-01/point-i32; parity=pending; benchmark=pending
fn execute_point(
    image: &pillow_rs::Image,
    operation: PointExecution,
    context: Option<pillow_rs::ExecutionContext>,
) -> Result<pillow_rs::Image, pillow_rs::PilError> {
    match operation {
        PointExecution::ScalarTransform { scale, offset } => match context {
            Some(context) => pillow_rs::image_eval_point_transform_with_execution_context(
                image, scale, offset, context,
            ),
            None => pillow_rs::image_eval_point_transform(image, scale, offset),
        },
        PointExecution::FloatLut(lut) => match context {
            Some(context) => {
                pillow_rs::image_eval_float_with_execution_context(image, &lut, context)
            }
            None => pillow_rs::image_eval_float(image, &lut),
        },
        PointExecution::IntegerLut(lut) => pillow_rs::image_eval_point_i32(image, &lut, context),
        PointExecution::ModeLut { target, lut } => match context {
            Some(context) => pillow_rs::image_eval_point_mode_with_execution_context(
                image, target, &lut, context,
            ),
            None => pillow_rs::image_eval_point_mode(image, target, &lut),
        },
        PointExecution::ReplicatedModeLut { target, lut } => match context {
            Some(context) => {
                pillow_rs::image_eval_point_mode_replicated_for_image_with_execution_context(
                    image, target, &lut, context,
                )
            }
            None => pillow_rs::image_eval_point_mode_replicated_for_image(image, target, &lut),
        },
        PointExecution::ReplicatedLut(lut) => match context {
            Some(context) => pillow_rs::image_eval_replicated_for_image_with_execution_context(
                image, &lut, context,
            ),
            None => pillow_rs::image_eval_replicated_for_image(image, &lut),
        },
        PointExecution::ValidatedLut(lut) => match context {
            Some(context) => {
                pillow_rs::image_eval_validated_with_execution_context(image, &lut, context)
            }
            None => pillow_rs::image_eval_validated(image, &lut),
        },
        PointExecution::ExplicitSameModeLut { lut, repeat } => match context {
            Some(context) => pillow_rs::image_eval_explicit_same_mode_with_execution_context(
                image, &lut, repeat, context,
            ),
            None => pillow_rs::image_eval_explicit_same_mode(image, &lut, repeat),
        },
    }
}

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn point_lut_items_from_python(input: &Bound<'_, PyAny>) -> PyResult<Vec<Py<PyAny>>> {
    if input.is_callable() {
        let mut values = Vec::with_capacity(256);
        for sample in 0..256u32 {
            values.push(input.call1((sample,))?.unbind());
        }
        return Ok(values);
    }

    input
        .try_iter()?
        .map(|value| value.map(|value| value.unbind()))
        .collect()
}

// VERIFY: source=reviewed@2027-01-02/point-sequence-protocol; parity=pass@2027-01-02/native-arm64-point-host; benchmark=pass@2027-01-02/point-default-workloads
#[allow(unsafe_code)] // PySequence_Check preserves the ImagingCore protocol order.
fn point_unrounded_lut_items_from_python(
    input: &Bound<'_, PyAny>,
    source: pillow_rs::Mode,
    target: Option<pillow_rs::Mode>,
) -> PyResult<Vec<Py<PyAny>>> {
    // Pillow's unrounded LUT core path checks PySequence_Check, then calls
    // PySequence_Size before snapshotting or converting any item.
    // SAFETY: `input` is a live Python object and this adapter holds the GIL.
    if unsafe { pyo3::ffi::PySequence_Check(input.as_ptr()) } == 0 {
        return Err(PyTypeError::new_err("argument must be a sequence"));
    }
    let length = input.len()?;
    if target == Some(pillow_rs::Mode::ImageF32) {
        if length != 256 {
            return Err(PyValueError::new_err("wrong number of lut entries"));
        }
    } else {
        pillow_rs::validate_point_lut_length(source, target, length, false).map_err(map_error)?;
    }

    let values = if input.is_exact_instance_of::<PyList>() {
        let items = input.cast::<PyList>()?;
        (0..length)
            .map(|index| items.get_item(index).map(|item| item.unbind()))
            .collect::<PyResult<Vec<_>>>()?
    } else if input.is_exact_instance_of::<PyTuple>() {
        let items = input.cast::<PyTuple>()?;
        (0..length)
            .map(|index| items.get_item(index).map(|item| item.unbind()))
            .collect::<PyResult<Vec<_>>>()?
    } else {
        point_lut_items_from_python(input)?
    };
    if values.len() != length {
        return Err(PyValueError::new_err("wrong number of lut entries"));
    }
    Ok(values)
}

// VERIFY: source=reviewed@2027-01-01/point-integer-round; parity=pending; benchmark=pending
fn point_round_lut_items(values: Vec<Py<PyAny>>, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
    // Built-in integers already have the result of round(). Keep subclasses
    // and other numeric objects on the Python protocol path.
    if values
        .iter()
        .all(|value| value.bind(py).is_exact_instance_of::<PyInt>())
    {
        return Ok(values);
    }
    let round = py.import("builtins")?.getattr("round")?;
    values
        .into_iter()
        .map(|value| round.call1((value.bind(py),)).map(|value| value.unbind()))
        .collect()
}

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn point_lut_to_bytes(values: &[Py<PyAny>], py: Python<'_>) -> PyResult<Vec<u8>> {
    values
        .iter()
        .map(|value| {
            value
                .bind(py)
                .extract::<std::os::raw::c_long>()
                // Pillow narrows PyLong_AsLong to C `int` before CLIP8.
                .map(|value| (value as i32).clamp(0, 255) as u8)
        })
        .collect()
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
fn point_lut_to_i32(values: &[Py<PyAny>], py: Python<'_>) -> PyResult<Vec<i32>> {
    values
        .iter()
        .map(|value| {
            value
                .bind(py)
                .extract::<std::os::raw::c_long>()
                .map(|value| value as i32)
        })
        .collect()
}

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn point_lut_to_floats(values: &[Py<PyAny>], py: Python<'_>) -> PyResult<Vec<f64>> {
    values
        .iter()
        .map(|value| value.bind(py).extract::<f64>())
        .collect()
}

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn point_mode_rounds_lut(mode: Option<&Bound<'_, PyAny>>, py: Python<'_>) -> PyResult<bool> {
    let Some(mode) = mode else {
        return Ok(true);
    };
    mode.rich_compare(PyString::new(py, "F"), CompareOp::Ne)?
        .is_truthy()
}

// VERIFY: source=reviewed@2027-01-01/point-mode-errors; parity=pending; benchmark=pending
fn point_target_mode(mode: Option<&Bound<'_, PyAny>>) -> PyResult<Option<pillow_rs::Mode>> {
    let Some(mode) = mode else {
        return Ok(None);
    };
    if !mode.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(format!(
            "argument 2 must be str or None, not {}",
            mode.get_type().name()?
        )));
    }
    let mode = mode.extract::<String>()?;
    Ok(pillow_rs::Mode::from_pillow_name(&mode))
}

// Pillow's affine branch covers I, native I;16, and F. Rust also applies the
// same native-u16 operation to endian-specific I;16 identities.
// NO_PILLOW_SUPPORT: Pillow 13 rejects callable I;16L/B/N point routes.
// TODO(pillow-rs#3ptb): add target-only output and fault records for I;16L/B/N.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn point_uses_affine_transform(mode: pillow_rs::Mode) -> bool {
    matches!(
        mode,
        pillow_rs::Mode::ImageI32
            | pillow_rs::Mode::ImageI16
            | pillow_rs::Mode::ImageI16L
            | pillow_rs::Mode::ImageI16B
            | pillow_rs::Mode::ImageI16N
            | pillow_rs::Mode::ImageF32
    )
}

// VERIFY: source=reviewed@2027-01-01/point-unrounded-routing; parity=pending; benchmark=pending
fn point_lut_execution(
    input: &Bound<'_, PyAny>,
    mode: Option<&Bound<'_, PyAny>>,
    source_mode: pillow_rs::Mode,
    callable: bool,
    py: Python<'_>,
) -> PyResult<PointExecution> {
    // Pillow constructs callable LUTs before comparing mode with "F";
    // sequence iteration and rounding happen after that comparison.
    let callback_values = callable
        .then(|| point_lut_items_from_python(input))
        .transpose()?;
    let round_lut = point_mode_rounds_lut(mode, py)?;
    // The core parser checks the mode argument before reading a
    // non-rounded F LUT; rounded LUTs are iterated before core parsing.
    let early_target_mode = if round_lut {
        None
    } else {
        Some(point_target_mode(mode)?)
    };
    let values = match callback_values {
        Some(values) => values,
        None if round_lut => point_lut_items_from_python(input)?,
        None => {
            point_unrounded_lut_items_from_python(input, source_mode, early_target_mode.flatten())?
        }
    };
    let values = if round_lut {
        point_round_lut_items(values, py)?
    } else {
        values
    };
    // This typed conversion follows Pillow's LUT callback, mode comparison,
    // and optional round calls. Unknown strings retain the source mode.
    let target_mode = match early_target_mode {
        Some(target_mode) => target_mode,
        None => point_target_mode(mode)?,
    };
    let float_output = target_mode == Some(pillow_rs::Mode::ImageF32);
    if !float_output {
        pillow_rs::validate_point_lut_length(source_mode, target_mode, values.len(), callable)
            .map_err(map_error)?;
    }
    let operation = if float_output {
        let entries = if callable {
            values.len().checked_mul(source_mode.pillow_band_count())
        } else {
            Some(values.len())
        };
        if entries != Some(256) {
            return Err(PyValueError::new_err("wrong number of lut entries"));
        }
        PointExecution::FloatLut(point_lut_to_floats(&values, py)?)
    } else if target_mode == Some(pillow_rs::Mode::ImageI32)
        && matches!(
            source_mode,
            pillow_rs::Mode::One | pillow_rs::Mode::ImageLuma8 | pillow_rs::Mode::ImagePalette8
        )
    {
        PointExecution::IntegerLut(point_lut_to_i32(&values, py)?)
    } else {
        let lut = point_lut_to_bytes(&values, py)?;
        match (callable, target_mode) {
            (_, Some(target))
                if target == source_mode
                    && (2..=4).contains(&target.pillow_band_count())
                    && target != pillow_rs::Mode::ImageI32 =>
            {
                PointExecution::ExplicitSameModeLut {
                    lut,
                    repeat: callable,
                }
            }
            (_, Some(target)) if target == source_mode => {
                if callable {
                    PointExecution::ReplicatedLut(lut)
                } else {
                    PointExecution::ValidatedLut(lut)
                }
            }
            (true, Some(target)) => PointExecution::ReplicatedModeLut { target, lut },
            (true, None) => PointExecution::ReplicatedLut(lut),
            (false, Some(target)) => PointExecution::ModeLut { target, lut },
            (false, None) => PointExecution::ValidatedLut(lut),
        }
    };
    Ok(operation)
}

#[pymethods]
impl PyImage {
    /// Applies a sequence or callable LUT through the Rust-owned public path.
    // Pillow's public wrapper loads first; scalar affine transforms return
    // without consulting the supplied mode. Rust additionally supports native
    // u16 transforms for I;16L/B/N.
    // Byte LUTs compare with "F" after callable evaluation and extract the
    // typed mode after optional round.
    // VERIFY: source=reviewed@2027-01-01/point-unrounded-routing; parity=pending; benchmark=pending
    #[pyo3(signature = (input, mode=None, execution_context=None))]
    fn point(
        slf: Py<Self>,
        input: &Bound<'_, PyAny>,
        mode: Option<&Bound<'_, PyAny>>,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<PyImage> {
        let source_mode = slf
            .bind(py)
            .borrow()
            .inner
            .mode_identity()
            .map_err(map_error)?;
        let callable = input.is_callable();
        let operation = if callable && point_uses_affine_transform(source_mode) {
            let (scale, offset) = point_transform_from_python(input, py)?;
            PointExecution::ScalarTransform { scale, offset }
        } else if source_mode == pillow_rs::Mode::ImageF32 {
            return Err(map_error(pillow_rs::PilError::ValueError(
                "point operation not supported for this mode".into(),
            )));
        } else {
            point_lut_execution(input, mode, source_mode, callable, py)?
        };
        let route = route_from_context(execution_context, py);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        py.detach(move || match route {
            Some(route) => execute_point(&inner, operation, Some(route.context)),
            None => execute_point(&inner, operation, None),
        })
        .map(|i| PyImage {
            inner: route_pending_image(i, route),
        })
        .map_err(map_error)
    }
}
