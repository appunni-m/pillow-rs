//! Python numeric-protocol boundary for customized ImageStat attributes.
//!
//! Ordinary histograms use the native statistics strategies. This path keeps
//! Python objects intact when callers replace bins, cached values, or bands.

use pyo3::IntoPyObject;
use pyo3::prelude::{Bound, Py, PyAny, PyResult, Python};
use pyo3::types::{PyAnyMethods, PyFloat, PyInt, PyList, PyListMethods, PySlice};

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
pub(super) fn native_dependencies(
    property: &str,
    bands: &Bound<'_, PyAny>,
    count: Option<&Bound<'_, PyAny>>,
    sum: Option<&Bound<'_, PyAny>>,
    sum2: Option<&Bound<'_, PyAny>>,
    variance: Option<&Bound<'_, PyAny>>,
) -> bool {
    if matches!(property, "mean" | "median" | "rms" | "var" | "stddev")
        && !native_list(bands, |value| {
            super::analysis::is_builtin_stat_integer(value) && value.extract::<usize>().is_ok()
        })
    {
        return false;
    }
    let integers =
        |values: &Bound<'_, PyAny>| native_list(values, super::analysis::is_builtin_stat_integer);
    match property {
        "median" => count.is_none_or(integers),
        "mean" => count.is_none_or(integers) && sum.is_none_or(integers),
        "rms" => count.is_none_or(integers) && sum2.is_none_or(integers),
        "var" => {
            count.is_none_or(integers) && sum.is_none_or(integers) && sum2.is_none_or(integers)
        }
        "stddev" => variance.is_none_or(|values| {
            native_list(values, |value| {
                value.is_exact_instance_of::<PyFloat>()
                    || super::analysis::is_builtin_stat_integer(value)
            })
        }),
        _ => true,
    }
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
fn native_list(values: &Bound<'_, PyAny>, predicate: impl Fn(&Bound<'_, PyAny>) -> bool) -> bool {
    values
        .cast_exact::<PyList>()
        .is_ok_and(|values| values.iter().all(|value| predicate(&value)))
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
#[allow(clippy::too_many_arguments)]
pub(super) fn property(
    data: &Bound<'_, PyAny>,
    bands: &Bound<'_, PyAny>,
    property: &str,
    count: Option<&Bound<'_, PyAny>>,
    sum: Option<&Bound<'_, PyAny>>,
    sum2: Option<&Bound<'_, PyAny>>,
    variance: Option<&Bound<'_, PyAny>>,
    py: Python<'_>,
) -> PyResult<Py<PyAny>> {
    let result = PyList::empty(py);
    if matches!(property, "count" | "sum" | "sum2" | "extrema") {
        let length = data.len()?;
        for start in (0..length).step_by(256) {
            let value = histogram_band(data, property, start, py)?;
            result.append(value)?;
        }
    } else {
        for band in bands.try_iter()? {
            let band = band?;
            let value = derived_band(data, &band, property, count, sum, sum2, variance, py)?;
            result.append(value)?;
        }
    }
    Ok(result.into())
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
fn histogram_band<'py>(
    data: &Bound<'py, PyAny>,
    property: &str,
    start: usize,
    py: Python<'py>,
) -> PyResult<Bound<'py, PyAny>> {
    if property == "count" {
        let slice = py
            .get_type::<PySlice>()
            .call1((start, start.saturating_add(256)))?;
        return py
            .import("builtins")?
            .getattr("sum")?
            .call1((data.get_item(slice)?,));
    }
    if property == "extrema" {
        let slice = py.get_type::<PySlice>().call1((start, py.None()))?;
        let tail = data.get_item(slice)?;
        let mut minimum = 255;
        let mut maximum = 0;
        for bin in 0..256 {
            if tail.get_item(bin)?.is_truthy()? {
                minimum = bin;
                break;
            }
        }
        for bin in (0..256).rev() {
            if tail.get_item(bin)?.is_truthy()? {
                maximum = bin;
                break;
            }
        }
        return (minimum, maximum)
            .into_pyobject(py)
            .map(|value| value.into_any());
    }
    let mut total = PyInt::new(py, 0).into_any();
    for bin in 0..256 {
        let weight = if property == "sum2" { bin * bin } else { bin };
        let term = PyInt::new(py, weight).mul(data.get_item(start + bin)?)?;
        // Pillow uses += here, which can invoke a numeric subclass's __iadd__.
        #[allow(unsafe_code)]
        let pointer = unsafe { pyo3::ffi::PyNumber_InPlaceAdd(total.as_ptr(), term.as_ptr()) };
        // SAFETY: the Python API returns a new reference or sets an exception.
        #[allow(unsafe_code)]
        {
            total = unsafe { Bound::from_owned_ptr_or_err(py, pointer)? };
        }
    }
    Ok(total)
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
#[allow(clippy::too_many_arguments)]
fn derived_band<'py>(
    data: &Bound<'py, PyAny>,
    band: &Bound<'py, PyAny>,
    property: &str,
    count: Option<&Bound<'py, PyAny>>,
    sum: Option<&Bound<'py, PyAny>>,
    sum2: Option<&Bound<'py, PyAny>>,
    variance: Option<&Bound<'py, PyAny>>,
    py: Python<'py>,
) -> PyResult<Bound<'py, PyAny>> {
    if property == "stddev" {
        return sqrt(dependency(variance, "var")?.get_item(band)?, py);
    }
    let counts = dependency(count, "count")?;
    let count = counts.get_item(band)?;
    if property == "median" {
        let half = count.floor_div(2)?;
        let start = band.mul(256)?;
        let mut cumulative = PyInt::new(py, 0).into_any();
        for bin in 0..256 {
            let index = start.add(bin)?;
            cumulative = cumulative.add(data.get_item(index)?)?;
            if cumulative.gt(&half)? {
                return Ok(PyInt::new(py, bin).into_any());
            }
        }
        return Ok(PyInt::new(py, 255).into_any());
    }
    if !count.is_truthy()? {
        return Ok(PyInt::new(py, 0).into_any());
    }
    match property {
        "mean" => dependency(sum, "sum")?.get_item(band)?.div(count),
        "rms" => sqrt(dependency(sum2, "sum2")?.get_item(band)?.div(count)?, py),
        "var" => {
            let squared_sum = dependency(sum2, "sum2")?.get_item(band)?;
            let sum = dependency(sum, "sum")?.get_item(band)?;
            let correction = sum.pow(2, py.None())?.div(&count)?;
            squared_sum.sub(correction)?.div(count)
        }
        _ => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "unknown ImageStat property {property:?}"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
fn dependency<'a, 'py>(
    values: Option<&'a Bound<'py, PyAny>>,
    property: &str,
) -> PyResult<&'a Bound<'py, PyAny>> {
    values.ok_or_else(|| {
        pyo3::exceptions::PyRuntimeError::new_err(format!(
            "ImageStat {property} request omitted a cached dependency"
        ))
    })
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=n/a
fn sqrt<'py>(value: Bound<'py, PyAny>, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
    py.import("math")?.getattr("sqrt")?.call1((value,))
}

/// Evaluate properties in iteration order when bands is a custom or one-shot
/// iterable. Cached dependencies are requested only for a visited band.
// VERIFY: source=reviewed@2027-01-02/stat-host-iteration; parity=pending; benchmark=n/a
pub(super) fn dynamic_property(
    owner: &Bound<'_, PyAny>,
    property: &str,
    py: Python<'_>,
) -> PyResult<Py<PyAny>> {
    let result = PyList::empty(py);
    for band in owner.getattr("bands")?.try_iter()? {
        let band = band?;
        let mut count = None;
        let mut sum = None;
        let mut sum2 = None;
        let mut variance = None;
        let mut data = py.None().into_bound(py);
        if property == "stddev" {
            variance = Some(owner.getattr("var")?);
        } else {
            count = Some(owner.getattr("count")?);
            if property == "median" {
                data = owner.getattr("h")?;
            } else if count.as_ref().unwrap().get_item(&band)?.is_truthy()? {
                if matches!(property, "rms" | "var") {
                    sum2 = Some(owner.getattr("sum2")?);
                }
                if matches!(property, "mean" | "var") {
                    sum = Some(owner.getattr("sum")?);
                }
            }
        }
        result.append(derived_band(
            &data,
            &band,
            property,
            count.as_ref(),
            sum.as_ref(),
            sum2.as_ref(),
            variance.as_ref(),
            py,
        )?)?;
    }
    Ok(result.into())
}
