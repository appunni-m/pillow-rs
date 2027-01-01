use super::arrays::image_info_to_python;
use super::execution::{PyExecutionContext, route_from_context, route_pending_image};
use crate::*;
use pyo3::basic::CompareOp;
use pyo3::pymethods;
use pyo3::types::PyTupleMethods;
use pyo3::{pyfunction, wrap_pyfunction};

fn imaging_core_mask(mask: Option<&Bound<'_, PyAny>>) -> PyResult<Option<pillow_rs::Image>> {
    let Some(mask) = mask else {
        return Ok(None);
    };
    let core = mask.cast::<super::PyImage>().map_err(|_| {
        let type_name = mask
            .get_type()
            .name()
            .map_or_else(|_| "object".into(), |name| name.to_string());
        pyo3::exceptions::PyTypeError::new_err(format!(
            "argument 2 must be ImagingCore, not {type_name}"
        ))
    })?;
    Ok(Some(core.borrow().inner.clone()))
}

enum ParsedStatHistogram {
    Integer(Vec<u64>),
    BigInteger(Vec<pillow_rs::StatInteger>),
    Float(Vec<f64>),
}

impl ParsedStatHistogram {
    // VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
    fn as_core(&self) -> pillow_rs::StatHistogram<'_> {
        match self {
            Self::Integer(values) => pillow_rs::StatHistogram::Integer(values),
            Self::BigInteger(values) => pillow_rs::StatHistogram::BigInteger(values),
            Self::Float(values) => pillow_rs::StatHistogram::Float(values),
        }
    }
}

enum ParsedStatSeries {
    Integer(Vec<i64>),
    BigInteger(Vec<pillow_rs::StatInteger>),
    Float(Vec<f64>),
}

impl ParsedStatSeries {
    // VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
    fn as_core(&self) -> pillow_rs::StatSeries<'_> {
        match self {
            Self::Integer(values) => pillow_rs::StatSeries::Integer(values),
            Self::BigInteger(values) => pillow_rs::StatSeries::BigInteger(values),
            Self::Float(values) => pillow_rs::StatSeries::Float(values),
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=pending
fn stat_histogram_from_python(data: &Bound<'_, PyAny>) -> PyResult<Option<ParsedStatHistogram>> {
    if let Ok(values) = data.cast_exact::<PyList>()
        && let Some(counts) = stat_nonnegative_list(values)
    {
        return Ok(Some(ParsedStatHistogram::Integer(counts)));
    }
    if let Ok(values) = data.cast_exact::<PyList>() {
        if values
            .iter()
            .all(|value| value.is_exact_instance_of::<pyo3::types::PyFloat>())
        {
            return Ok(Some(ParsedStatHistogram::Float(
                data.extract::<Vec<f64>>()?,
            )));
        }
        let mut integer_counts = Vec::with_capacity(values.len());
        let mut all_builtin_integers = true;
        let mut all_nonnegative_u64 = true;
        for value in values.iter() {
            if !is_builtin_stat_integer(&value) {
                all_builtin_integers = false;
                break;
            }
            match value.extract::<u64>() {
                Ok(count) => integer_counts.push(count),
                Err(_) => all_nonnegative_u64 = false,
            }
        }
        if all_builtin_integers {
            if all_nonnegative_u64 {
                return Ok(Some(ParsedStatHistogram::Integer(integer_counts)));
            }
            let integers = values
                .iter()
                .map(|value| stat_integer_from_python(&value))
                .collect::<PyResult<_>>()?;
            return Ok(Some(ParsedStatHistogram::BigInteger(integers)));
        }
    }
    Ok(None)
}

/// Read ordinary nonnegative integer bins, retaining the general parser for
/// subclasses, signed values and integers outside the native range.
// VERIFY: source=reviewed@2027-01-02/stat-histogram-fast-path; parity=pending; benchmark=pending
fn stat_nonnegative_list(values: &Bound<'_, PyList>) -> Option<Vec<u64>> {
    // An immutable snapshot permits borrowed iteration without retaining each
    // item or holding a list lock while extracting Python values.
    let snapshot = values.to_tuple();
    let mut counts = Vec::with_capacity(snapshot.len());
    let mut previous = std::ptr::null_mut();
    let mut previous_count = 0;
    for value in snapshot.iter_borrowed() {
        if value.as_ptr() != previous {
            if !is_builtin_stat_integer(&value) {
                return None;
            }
            previous_count = value.extract::<u64>().ok()?;
            previous = value.as_ptr();
        }
        counts.push(previous_count);
    }
    Some(counts)
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_series_from_python(data: &Bound<'_, PyAny>) -> PyResult<ParsedStatSeries> {
    if let Ok(values) = data.cast::<PyList>() {
        let mut integers = Vec::with_capacity(values.len());
        let mut all_builtin_integers = true;
        let mut all_i64 = true;
        for value in values.iter() {
            if !is_builtin_stat_integer(&value) {
                all_builtin_integers = false;
                break;
            }
            match value.extract::<i64>() {
                Ok(value) => integers.push(value),
                Err(_) => all_i64 = false,
            }
        }
        if all_builtin_integers {
            if all_i64 {
                return Ok(ParsedStatSeries::Integer(integers));
            }
            let integers = values
                .iter()
                .map(|value| stat_integer_from_python(&value))
                .collect::<PyResult<_>>()?;
            return Ok(ParsedStatSeries::BigInteger(integers));
        }
    }
    Ok(ParsedStatSeries::Float(data.extract::<Vec<f64>>()?))
}

// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=pending
pub(super) fn is_builtin_stat_integer(value: &Bound<'_, PyAny>) -> bool {
    value.is_exact_instance_of::<PyInt>() || value.is_exact_instance_of::<pyo3::types::PyBool>()
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_integer_from_python(value: &Bound<'_, PyAny>) -> PyResult<pillow_rs::StatInteger> {
    let value = if value.is_exact_instance_of::<pyo3::types::PyBool>() {
        format!("{:x}", value.extract::<u8>()?)
    } else {
        value
            .call_method1("__format__", ("x",))?
            .extract::<String>()?
    };
    pillow_rs::StatInteger::from_hex(&value).ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err("invalid ImageStat integer representation")
    })
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_series_dependency<'a>(
    values: Option<&'a ParsedStatSeries>,
    property: &str,
) -> PyResult<pillow_rs::StatSeries<'a>> {
    values
        .ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err(format!(
                "ImageStat {property} request omitted a cached dependency"
            ))
        })
        .map(ParsedStatSeries::as_core)
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-edc333a877734f8fbd4e453124375a71; benchmark=pending
fn stat_float_dependency<'a>(values: Option<&'a [f64]>, property: &str) -> PyResult<&'a [f64]> {
    values.ok_or_else(|| {
        pyo3::exceptions::PyRuntimeError::new_err(format!(
            "ImageStat {property} request omitted a cached dependency"
        ))
    })
}

#[pymethods]
impl PyImage {
    /// Exercise the native Rust Stat strategy through the parity-only API.
    #[cfg(feature = "test-api")]
    #[pyo3(signature = (mask=None))]
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
    fn _migration_direct_stat(
        slf: Py<Self>,
        mask: Option<&Bound<'_, PyAny>>,
        py: Python<'_>,
    ) -> PyResult<Py<PyAny>> {
        let mask = match image_analysis_mask_from_python(mask)? {
            pillow_rs::ImageAnalysisMask::None => pillow_rs::ImageOpsMask::None,
            pillow_rs::ImageAnalysisMask::Image(mask) => pillow_rs::ImageOpsMask::Image(mask),
            pillow_rs::ImageAnalysisMask::Invalid(type_name) => {
                pillow_rs::ImageOpsMask::Invalid(type_name)
            }
        };
        let route = route_from_context(None, py);
        let execution_context = route.map(|route| route.context);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        let result = py
            .detach(move || inner.stat_formatted_with_mask_and_context(mask, execution_context))
            .map_err(map_error)?;
        stat_result_to_python(&result)
    }

    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    fn getextrema(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.getextrema_formatted(None, py)
    }

    /// Expose ImagingCore's low-level color count to Filter callbacks.
    fn getcolors(
        slf: Py<Self>,
        maxcolors: &Bound<'_, PyAny>,
        py: Python<'_>,
    ) -> PyResult<Option<Py<PyAny>>> {
        Self::getcolors_formatted(slf, Some(maxcolors), Some(false), None, py)
    }

    /// ImagingCore orders optional arguments as extrema, then mask.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    #[pyo3(signature = (extrema=None, mask=None))]
    fn histogram(
        slf: Py<Self>,
        extrema: Option<&Bound<'_, PyAny>>,
        mask: Option<&Bound<'_, PyAny>>,
        py: Python<'_>,
    ) -> PyResult<Vec<u32>> {
        let mask = imaging_core_mask(mask)?;
        let route = route_from_context(None, py);
        let execution_context = route.map(|route| route.context);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        let mode = inner.mode_identity().map_err(map_error)?;
        // ImagingCore parses an I/F range before the native histogram sees
        // the mask; the native masked histogram then ignores that range.
        let extrema = histogram_extrema_from_python(extrema, mode, false)?;
        py.detach(move || {
            inner.histogram_with_mask_and_extrema_with_context(
                mask.as_ref(),
                extrema,
                execution_context,
            )
        })
        .map_err(map_error)
    }

    /// ImagingCore orders optional arguments as extrema, then mask.
    #[pyo3(signature = (extrema=None, mask=None))]
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn entropy(
        slf: Py<Self>,
        extrema: Option<&Bound<'_, PyAny>>,
        mask: Option<&Bound<'_, PyAny>>,
        py: Python<'_>,
    ) -> PyResult<f64> {
        let mask = imaging_core_mask(mask)?;
        let route = route_from_context(None, py);
        let execution_context = route.map(|route| route.context);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        let mode = inner.mode_identity().map_err(map_error)?;
        let extrema = histogram_extrema_from_python(extrema, mode, false)?;
        py.detach(move || {
            inner.entropy_with_mask_and_extrema_with_context(
                mask.as_ref(),
                extrema,
                execution_context,
            )
        })
        .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    #[pyo3(signature = (alpha_only=1, execution_context=None))]
    fn getbbox(
        &self,
        alpha_only: i32,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<Option<(u32, u32, u32, u32)>> {
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let inner = route_pending_image(self.inner.clone(), route);
        // Pillow's ImagingCore parser accepts an optional C int, not a bool.
        py.detach(move || inner.getbbox_with_execution_context(alpha_only != 0, execution_context))
            .map_err(map_error)
    }

    /// Return extrema formatted as PIL expects.
    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    #[pyo3(signature = (execution_context=None))]
    fn getextrema_formatted(
        &self,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<Py<PyAny>> {
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let inner = route_pending_image(self.inner.clone(), route);
        let formatted = py
            .detach(move || inner.getextrema_formatted_with_context(execution_context))
            .map_err(map_error)?;
        Python::attach(|py| match formatted {
            pillow_rs::FormattedExtrema::Empty => Ok(py.None()),
            pillow_rs::FormattedExtrema::EmptyMultiple(bands) => {
                let values: Vec<Py<PyAny>> = (0..bands).map(|_| py.None()).collect();
                Ok(PyTuple::new(py, values)?.into_py_any(py)?)
            }
            pillow_rs::FormattedExtrema::Single((minimum, maximum)) => {
                Ok((minimum, maximum).into_py_any(py)?)
            }
            pillow_rs::FormattedExtrema::Multiple(values) => {
                let tuples: Vec<Py<PyAny>> = values
                    .into_iter()
                    .map(|(minimum, maximum)| (minimum, maximum).into_py_any(py))
                    .collect::<PyResult<_>>()?;
                Ok(PyTuple::new(py, tuples)?.into_py_any(py)?)
            }
            pillow_rs::FormattedExtrema::MultipleInteger(values) => {
                let tuples: Vec<Py<PyAny>> = values
                    .into_iter()
                    .map(|(minimum, maximum)| (minimum, maximum).into_py_any(py))
                    .collect::<PyResult<_>>()?;
                Ok(PyTuple::new(py, tuples)?.into_py_any(py)?)
            }
            pillow_rs::FormattedExtrema::MultipleFloat(values) => {
                let tuples: Vec<Py<PyAny>> = values
                    .into_iter()
                    .map(|(minimum, maximum)| (minimum, maximum).into_py_any(py))
                    .collect::<PyResult<_>>()?;
                Ok(PyTuple::new(py, tuples)?.into_py_any(py)?)
            }
            pillow_rs::FormattedExtrema::Integer((minimum, maximum)) => {
                Ok((minimum, maximum).into_py_any(py)?)
            }
            pillow_rs::FormattedExtrema::Float((minimum, maximum)) => {
                Ok((minimum, maximum).into_py_any(py)?)
            }
        })
    }
    /// Band names for the active image, delegated to the Rust core.
    fn getbands(&self) -> PyResult<Py<PyAny>> {
        let bands = self.inner.getbands().map_err(map_error)?;
        Python::attach(|py| {
            let objs: Vec<Py<PyAny>> = bands
                .iter()
                .map(|band| band.into_py_any(py))
                .collect::<PyResult<_>>()?;
            PyTuple::new(py, objs)?.into_py_any(py)
        })
    }

    // VERIFY: source=reviewed@2027-01-02/histogram-range-preflight; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=pending
    #[pyo3(signature = (mask=None, extrema=None, execution_context=None))]
    fn histogram_with_input(
        slf: Py<Self>,
        mask: Option<&Bound<'_, PyAny>>,
        extrema: Option<&Bound<'_, PyAny>>,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<Vec<u32>> {
        let mask = image_analysis_mask_from_python(mask)?;
        if matches!(&mask, pillow_rs::ImageAnalysisMask::Invalid(_)) {
            let inner = slf.bind(py).borrow().inner.clone();
            return py
                .detach(move || inner.histogram_with_input(mask))
                .map_err(map_error);
        }
        let masked = matches!(&mask, pillow_rs::ImageAnalysisMask::Image(_));
        let mode = {
            slf.bind(py)
                .borrow()
                .inner
                .mode_identity()
                .map_err(map_error)?
        };
        // The public wrapper has already requested getextrema for unmasked
        // I/F images. A None result is the native missing-range error.
        if !masked
            && extrema.is_none()
            && matches!(mode, pillow_rs::Mode::ImageI32 | pillow_rs::Mode::ImageF32)
        {
            return Err(crate::inputs::missing_extrema());
        }
        let extrema = histogram_extrema_from_python(extrema, mode, masked)?;
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        py.detach(move || {
            inner.histogram_with_input_and_extrema_with_context(mask, extrema, execution_context)
        })
        .map_err(map_error)
    }

    /// Return getcolors formatted as PIL expects.
    #[pyo3(signature = (maxcolors=None, histogram_mode=None, execution_context=None))]
    // The Python Image.getcolors adapter passes the result of its overridable
    // `self.mode in ("1", "L", "P")` branch after loading. Keep that branch
    // decision as a bool; pixel strategies use the actual DynamicImage mode.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn getcolors_formatted(
        slf: Py<Self>,
        maxcolors: Option<&Bound<'_, PyAny>>,
        histogram_mode: Option<bool>,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<Option<Py<PyAny>>> {
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        let mode = inner.mode_identity().map_err(map_error)?;
        let rust_histogram_mode = matches!(
            mode,
            pillow_rs::Mode::One | pillow_rs::Mode::ImageLuma8 | pillow_rs::Mode::ImagePalette8
        );
        let histogram_mode = histogram_mode.unwrap_or(rust_histogram_mode);
        let formatted = if histogram_mode {
            py.detach(move || inner.getcolors_via_histogram_mode_with_context(execution_context))
                .map_err(map_error)?
        } else {
            let maxcolors = maxcolors
                .map(|value| value.extract::<i32>())
                .transpose()?
                .unwrap_or(256);
            py.detach({
                let inner = inner.clone();
                move || {
                    inner.getcolors_via_low_level_mode_with_signed_limit_and_context(
                        maxcolors,
                        execution_context,
                    )
                }
            })
            .map_err(map_error)?
        };
        let Some(results) = formatted else {
            return Ok(None);
        };
        let values = PyList::new(
            py,
            results
                .into_iter()
                .map(|(count, color)| getcolors::PyGetColorsEntry { count, color }),
        )?;
        if histogram_mode {
            if let Some(maxcolors) = maxcolors {
                let too_many = PyInt::new(py, values.len())
                    .rich_compare(maxcolors, CompareOp::Gt)?
                    .is_truthy()?;
                if too_many {
                    return Ok(None);
                }
            }
        }
        Ok(Some(values.into_py_any(py)?))
    }

    // VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    #[pyo3(signature = (execution_context=None))]
    fn getprojection(
        &self,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<(Vec<u32>, Vec<u32>)> {
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let inner = route_pending_image(self.inner.clone(), route);
        py.detach(move || inner.getprojection_with_context(execution_context))
            .map_err(map_error)
    }

    #[pyo3(signature = (mask=None, extrema=None, execution_context=None))]
    // VERIFY: source=reviewed@2027-01-02/entropy-range-preflight; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=pending
    fn entropy_with_input(
        slf: Py<Self>,
        mask: Option<&Bound<'_, PyAny>>,
        extrema: Option<&Bound<'_, PyAny>>,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<f64> {
        let mask = image_analysis_mask_from_python(mask)?;
        if matches!(&mask, pillow_rs::ImageAnalysisMask::Invalid(_)) {
            let inner = slf.bind(py).borrow().inner.clone();
            return py
                .detach(move || inner.entropy_with_input(mask))
                .map_err(map_error);
        }
        let masked = matches!(&mask, pillow_rs::ImageAnalysisMask::Image(_));
        if !masked && extrema.is_none() {
            let mode = slf
                .bind(py)
                .borrow()
                .inner
                .mode_identity()
                .map_err(map_error)?;
            if matches!(mode, pillow_rs::Mode::ImageI32 | pillow_rs::Mode::ImageF32) {
                return Err(crate::inputs::missing_extrema());
            }
        }
        // Pillow's public Image.entropy only forwards extrema for I/F images
        // without a mask. Other modes and the masked route ignore the value.
        let extrema = if masked || extrema.is_none() {
            None
        } else {
            let mode = slf
                .bind(py)
                .borrow()
                .inner
                .mode_identity()
                .map_err(map_error)?;
            match mode {
                pillow_rs::Mode::ImageI32 | pillow_rs::Mode::ImageF32 => {
                    histogram_extrema_from_python(extrema, mode, false)?
                }
                _ => None,
            }
        };
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let inner = slf.bind(py).borrow().inner.clone();
        let inner = route_pending_image(inner, route);
        py.detach(move || {
            inner.entropy_with_input_and_extrema_with_context(mask, extrema, execution_context)
        })
        .map_err(map_error)
    }

    fn compatibility_info(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        image_info_to_python(py, self.inner.compatibility_info())
    }

    fn converted_compatibility_info(
        &self,
        py: Python<'_>,
        target_mode: &str,
    ) -> PyResult<Py<PyAny>> {
        let info = pillow_rs::Mode::from_pillow_name(target_mode)
            .map(|mode| self.inner.converted_compatibility_info(mode))
            .unwrap_or_default();
        image_info_to_python(py, info)
    }
}

#[pyfunction]
// VERIFY: source=reviewed@2027-01-02/stat-host-protocol; parity=pending; benchmark=pending
fn stat_from_histogram(data: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    let histogram = match stat_histogram_from_python(data)? {
        Some(histogram) => histogram,
        None => ParsedStatHistogram::Float(data.extract::<Vec<f64>>()?),
    };
    match histogram {
        ParsedStatHistogram::Integer(integer_counts) => {
            let result = pillow_rs::stat_from_integer_histogram(&integer_counts);
            stat_result_to_python(&result)
        }
        ParsedStatHistogram::BigInteger(integer_counts) => {
            let result =
                pillow_rs::stat_from_big_integer_histogram(&integer_counts).map_err(map_error)?;
            stat_result_to_python(&result)
        }
        ParsedStatHistogram::Float(data) => {
            let result = pillow_rs::stat_from_histogram(&data);
            stat_result_to_python(&result)
        }
    }
}

#[pyfunction]
#[pyo3(signature = (data, bands, property, count=None, sum=None, sum2=None, variance=None))]
// VERIFY: source=reviewed@2027-01-02/stat-count-reader; parity=pending; benchmark=pending
fn stat_histogram_property(
    data: &Bound<'_, PyAny>,
    bands: &Bound<'_, PyAny>,
    property: &str,
    count: Option<&Bound<'_, PyAny>>,
    sum: Option<&Bound<'_, PyAny>>,
    sum2: Option<&Bound<'_, PyAny>>,
    variance: Option<&Bound<'_, PyAny>>,
    py: Python<'_>,
) -> PyResult<Py<PyAny>> {
    if property == "count"
        && let Some(result) = try_stat_count(data)
    {
        return stat_value_to_python(py, &result);
    }
    if property == "median"
        && let Some(result) = try_stat_median(data, bands, count)?
    {
        return stat_value_to_python(py, &result);
    }
    // Cached properties such as mean and variance only read their cached
    // dependencies. The public histogram may have changed since they were
    // calculated, so do not inspect it for these requests.
    let uses_histogram = matches!(property, "count" | "sum" | "sum2" | "median" | "extrema");
    let histogram = if uses_histogram {
        stat_histogram_from_python(data)?
    } else {
        Some(ParsedStatHistogram::Integer(Vec::new()))
    };
    // Python's sum() uses interpreter-specific compensated float accumulation.
    // Keep user-supplied float counts on the host numeric-protocol path.
    if histogram.is_none()
        || (property == "count" && matches!(histogram, Some(ParsedStatHistogram::Float(_))))
        || !super::stat_host::native_dependencies(property, bands, count, sum, sum2, variance)
    {
        return super::stat_host::property(data, bands, property, count, sum, sum2, variance, py);
    }
    let histogram = histogram.expect("native histogram checked above");
    let bands = if matches!(property, "mean" | "median" | "rms" | "var" | "stddev") {
        bands.extract::<Vec<usize>>()?
    } else {
        Vec::new()
    };
    let count = count.map(stat_series_from_python).transpose()?;
    let sum = sum.map(stat_series_from_python).transpose()?;
    let sum2 = sum2.map(stat_series_from_python).transpose()?;
    let variance = variance
        .map(|values| values.extract::<Vec<f64>>())
        .transpose()?;
    let histogram = histogram.as_core();
    let request = match property {
        "count" => pillow_rs::StatPropertyRequest::Count(histogram),
        "sum" => pillow_rs::StatPropertyRequest::Sum(histogram),
        "sum2" => pillow_rs::StatPropertyRequest::Sum2(histogram),
        "mean" => pillow_rs::StatPropertyRequest::Mean {
            bands: &bands,
            sum: stat_series_dependency(sum.as_ref(), "sum")?,
            count: stat_series_dependency(count.as_ref(), "count")?,
        },
        "median" => pillow_rs::StatPropertyRequest::Median {
            histogram,
            bands: &bands,
            count: stat_series_dependency(count.as_ref(), "count")?,
        },
        "rms" => pillow_rs::StatPropertyRequest::Rms {
            bands: &bands,
            sum2: stat_series_dependency(sum2.as_ref(), "sum2")?,
            count: stat_series_dependency(count.as_ref(), "count")?,
        },
        "var" => pillow_rs::StatPropertyRequest::Variance {
            bands: &bands,
            sum: stat_series_dependency(sum.as_ref(), "sum")?,
            sum2: stat_series_dependency(sum2.as_ref(), "sum2")?,
            count: stat_series_dependency(count.as_ref(), "count")?,
        },
        "stddev" => pillow_rs::StatPropertyRequest::Stddev {
            bands: &bands,
            variance: stat_float_dependency(variance.as_deref(), "var")?,
        },
        "extrema" => pillow_rs::StatPropertyRequest::Extrema(histogram),
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "unknown ImageStat property {property:?}"
            )));
        }
    };
    let result = pillow_rs::stat_histogram_property(request).map_err(map_error)?;
    stat_value_to_python(py, &result)
}

/// Count ordinary integer bins directly from a stable snapshot. Any other
/// value returns to the general path, which preserves Python arithmetic.
// VERIFY: source=reviewed@2027-01-02/stat-count-reader; parity=pending; benchmark=pending
fn try_stat_count(data: &Bound<'_, PyAny>) -> Option<pillow_rs::StatValue> {
    let values = data.cast_exact::<PyList>().ok()?.to_tuple();
    let mut previous = std::ptr::null_mut();
    let mut previous_count = 0;
    pillow_rs::stat_count_nonnegative_by(values.len(), |index| {
        let value = values.get_borrowed_item(index).ok()?;
        if value.as_ptr() != previous {
            if !is_builtin_stat_integer(value.as_any()) {
                return None;
            }
            previous_count = value.extract::<u64>().ok()?;
            previous = value.as_ptr();
        }
        Some(previous_count)
    })
}

/// Read just the visited bins for ordinary integer histograms. Other input
/// types use the general property path, including its error handling.
// VERIFY: source=reviewed@2027-01-02/stat-median-reader; parity=pass@2027-01-02/native-arm64-stat-public; benchmark=pending
fn try_stat_median(
    data: &Bound<'_, PyAny>,
    bands: &Bound<'_, PyAny>,
    count: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<pillow_rs::StatValue>> {
    let (Ok(data), Ok(bands), Some(count)) = (
        data.cast_exact::<PyList>(),
        bands.cast_exact::<PyList>(),
        count.and_then(|value| value.cast_exact::<PyList>().ok()),
    ) else {
        return Ok(None);
    };
    if !bands.iter().all(|value| is_builtin_stat_integer(&value))
        || !count.iter().all(|value| is_builtin_stat_integer(&value))
    {
        return Ok(None);
    }
    let (Ok(bands), Ok(count)) = (bands.extract::<Vec<usize>>(), count.extract::<Vec<i64>>())
    else {
        return Ok(None);
    };
    pillow_rs::stat_median_nonnegative_by(&bands, &count, |index| {
        let Ok(value) = data.get_item(index) else {
            return Ok(None);
        };
        if !is_builtin_stat_integer(&value) {
            return Ok(None);
        }
        Ok(value.extract::<u64>().ok())
    })
    .map_err(map_error)
}

// VERIFY: source=reviewed@2027-01-02/stat-host-iteration; parity=pending; benchmark=n/a
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(stat_from_histogram, m)?)?;
    m.add_function(wrap_pyfunction!(stat_histogram_property, m)?)?;
    m.add_function(wrap_pyfunction!(stat_dynamic_property, m)?)?;
    Ok(())
}

#[pyfunction]
// VERIFY: source=reviewed@2027-01-02/stat-host-iteration; parity=pending; benchmark=n/a
fn stat_dynamic_property(
    owner: &Bound<'_, PyAny>,
    property: &str,
    py: Python<'_>,
) -> PyResult<Py<PyAny>> {
    super::stat_host::dynamic_property(owner, property, py)
}
