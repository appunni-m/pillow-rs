use super::{Bound, PyAny, PyResult, PyTypeError, PyValueError, c_int_from_python};
use pyo3::exceptions::PyMemoryError;
use pyo3::types::{
    PyAnyMethods, PyByteArray, PyBytes, PyList, PyListMethods, PyString, PyTuple, PyTupleMethods,
    PyTypeMethods,
};

pub(crate) fn filter_size_from_python(
    size: &Bound<'_, PyAny>,
    negative_is_identity: bool,
) -> PyResult<u32> {
    let size = c_int_from_python(size)?;
    if size < 0 {
        if negative_is_identity {
            return Ok(0);
        }
        return Err(PyValueError::new_err("bad kernel size"));
    }
    Ok(size as u32)
}

pub(crate) fn filter_rank_from_python(rank: &Bound<'_, PyAny>) -> PyResult<u32> {
    let rank = c_int_from_python(rank)?;
    if rank < 0 {
        return Err(PyValueError::new_err("bad rank value"));
    }
    Ok(rank as u32)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=n/a
pub(crate) fn filter_size_pair_from_python(size: &Bound<'_, PyAny>) -> PyResult<(i32, i32)> {
    let (x, y) = nested_pair_from_python(size)?;
    let x = c_int_from_python(&x)?;
    let y = c_int_from_python(&y)?;
    Ok((x, y))
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=n/a
pub(crate) fn filter_kernel_from_python(
    kernel: &Bound<'_, PyAny>,
    size: (i32, i32),
) -> PyResult<Vec<f64>> {
    if !is_c_sequence(kernel) {
        return Err(PyTypeError::new_err("argument must be a sequence"));
    }

    let reported_length = kernel.len()?;
    let expected_length = i128::from(size.0) * i128::from(size.1);
    if i128::try_from(reported_length).ok() != Some(expected_length) {
        return Err(PyValueError::new_err("bad kernel size"));
    }

    let fast = sequence_fast(kernel)?;

    if let Ok(values) = fast.cast::<PyList>() {
        let length = values.len();
        if length != reported_length {
            return Err(PyValueError::new_err("bad kernel size"));
        }
        return kernel_items_to_f64(length, |index| values.get_item(index));
    }

    let values = fast.cast::<PyTuple>()?;
    let length = values.len();
    if length != reported_length {
        return Err(PyValueError::new_err("bad kernel size"));
    }
    kernel_items_to_f64(length, |index| values.get_item(index))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=n/a
fn nested_pair_from_python<'py>(
    value: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    if let Ok(items) = value.cast::<PyTuple>() {
        let length = items.len();
        if length != 2 {
            return Err(pair_length_error(length));
        }
        return Ok((items.get_item(0)?, items.get_item(1)?));
    }

    let is_tuple_parser_exclusion = value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyByteArray>();
    if !is_c_sequence(value) || is_tuple_parser_exclusion {
        let type_name = value.get_type().name()?.to_string();
        return Err(PyTypeError::new_err(format!(
            "argument 1 must be 2-item tuple, not {type_name}"
        )));
    }

    let reported_length = value.len()?;
    if reported_length != 2 {
        return Err(PyTypeError::new_err(format!(
            "argument 1 must be sequence of length 2, not {reported_length}"
        )));
    }

    let items = sequence_tuple(value)?;
    let items = items.cast::<PyTuple>()?;
    let actual_length = items.len();
    if actual_length != 2 {
        return Err(pair_length_error(actual_length));
    }
    Ok((items.get_item(0)?, items.get_item(1)?))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=n/a
fn pair_length_error(length: usize) -> pyo3::PyErr {
    PyTypeError::new_err(format!(
        "argument 1 must be tuple of length 2, not {length}"
    ))
}

// VERIFY: source=pending; parity=pending; benchmark=pending
#[allow(unsafe_code)] // Uses the CPython sequence protocol exposed by PyO3.
pub(crate) fn is_c_sequence(value: &Bound<'_, PyAny>) -> bool {
    // SAFETY: the bound object is live and the GIL is held for this predicate.
    unsafe { pyo3::ffi::PySequence_Check(value.as_ptr()) != 0 }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=n/a
#[allow(unsafe_code)] // Adopts PySequence_Fast's new reference.
fn sequence_fast<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    const MUST_BE_SEQUENCE: &[u8] = b"argument must be a sequence\0";
    // SAFETY: `value` is live, the error message is NUL terminated, and the
    // API returns a new reference or sets a Python exception.
    let pointer =
        unsafe { pyo3::ffi::PySequence_Fast(value.as_ptr(), MUST_BE_SEQUENCE.as_ptr().cast()) };
    // SAFETY: PySequence_Fast returns an owned reference when non-null.
    unsafe { Bound::from_owned_ptr_or_err(value.py(), pointer) }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=n/a
#[allow(unsafe_code)] // Adopts PySequence_Tuple's new reference.
fn sequence_tuple<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    // SAFETY: `value` is live, and PySequence_Tuple returns a new reference or
    // sets a Python exception while the interpreter is attached.
    let pointer = unsafe { pyo3::ffi::PySequence_Tuple(value.as_ptr()) };
    // SAFETY: PySequence_Tuple returns an owned reference when non-null.
    unsafe { Bound::from_owned_ptr_or_err(value.py(), pointer) }
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=n/a
fn kernel_items_to_f64<'py>(
    length: usize,
    mut get_item: impl FnMut(usize) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Vec<f64>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(length)
        .map_err(|_| PyMemoryError::new_err(()))?;
    for index in 0..length {
        values.push(get_item(index)?.extract::<f64>()?);
    }
    Ok(values)
}

#[cfg(feature = "test-api")]
#[pyo3::pyfunction]
pub(crate) fn _arm_migration_test_fault(point: &str) -> PyResult<()> {
    pillow_rs::arm_fault(point).map_err(PyValueError::new_err)
}

#[cfg(feature = "test-api")]
#[pyo3::pyfunction]
pub(crate) fn _clear_migration_test_fault() {
    pillow_rs::clear_fault();
}

// VERIFY: source=reviewed@2027-01-01/blur-radius-parser; parity=pending; benchmark=pending
#[allow(unsafe_code)] // Uses the same CPython argument format as ImagingCore.
pub(crate) fn blur_radius_pair_from_python(radius: &Bound<'_, PyAny>) -> PyResult<(f32, f32)> {
    let py = radius.py();
    let arguments = PyTuple::new(py, [radius])?;
    let mut x = 0.0_f32;
    let mut y = 0.0_f32;
    // SAFETY: The live argument tuple is parsed while attached to Python.
    // Each `f` writes one initialized C float through its matching pointer.
    let parsed = unsafe {
        pyo3::ffi::PyArg_ParseTuple(
            arguments.as_ptr(),
            c"(ff)".as_ptr(),
            &mut x as *mut f32,
            &mut y as *mut f32,
        )
    };
    if parsed == 0 {
        return Err(pyo3::PyErr::fetch(py));
    }
    Ok((x, y))
}
