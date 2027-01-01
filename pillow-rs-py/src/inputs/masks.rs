use super::image_from_python;
use super::{Bound, Py, PyAny, PyResult, Python};
use pyo3::conversion::IntoPyObjectExt;
use pyo3::types::{PyAnyMethods, PyDictMethods, PyListMethods, PyTypeMethods};

pub(crate) fn imageops_mask_from_python(
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<pillow_rs::ImageOpsMask> {
    let Some(value) = value else {
        return Ok(pillow_rs::ImageOpsMask::None);
    };
    if let Some(mask) = image_from_python(value) {
        return Ok(pillow_rs::ImageOpsMask::Image(Box::new(mask)));
    }
    Ok(pillow_rs::ImageOpsMask::Invalid(
        value.get_type().name()?.to_string(),
    ))
}

// VERIFY: source=reviewed@2027-01-02/native-empty-mask; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=n/a
pub(crate) fn image_analysis_mask_from_python(
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<pillow_rs::ImageAnalysisMask> {
    let Some(value) = value else {
        return Ok(pillow_rs::ImageAnalysisMask::None);
    };
    // A supplied native ImagingCore represents a present mask even when it
    // contains zero pixels. Public Image methods already evaluated the Image's
    // truthiness before passing its core here.
    if value.cast::<crate::PyImage>().is_ok()
        && let Some(mask) = image_from_python(value)
    {
        return Ok(pillow_rs::ImageAnalysisMask::Image(Box::new(mask)));
    }
    if !value.is_truthy()? {
        return Ok(pillow_rs::ImageAnalysisMask::None);
    };
    if let Some(mask) = image_from_python(value) {
        return Ok(pillow_rs::ImageAnalysisMask::Image(Box::new(mask)));
    }
    Ok(pillow_rs::ImageAnalysisMask::Invalid(
        value.get_type().name()?.to_string(),
    ))
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub(crate) fn stat_result_to_python(result: &pillow_rs::StatResult) -> PyResult<Py<PyAny>> {
    Python::attach(|py| {
        let dict = pyo3::types::PyDict::new(py);
        macro_rules! set {
            ($key:expr, $field:ident) => {
                dict.set_item($key, stat_value_to_python(py, &result.$field)?)?;
            };
        }
        set!("count", count);
        set!("sum", sum);
        set!("sum2", sum2);
        set!("mean", mean);
        set!("median", median);
        set!("rms", rms);
        set!("var", var);
        set!("stddev", stddev);
        set!("extrema", extrema);
        dict.into_py_any(py)
    })
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
pub(crate) fn stat_value_to_python(
    py: Python<'_>,
    value: &pillow_rs::StatValue,
) -> PyResult<Py<PyAny>> {
    use pillow_rs::{StatNumber, StatValue};
    match value {
        StatValue::Int(value) => value.into_py_any(py),
        StatValue::Float(value) => value.into_py_any(py),
        StatValue::IntList(value) => value.into_py_any(py),
        StatValue::BigIntList(values) => {
            let output = pyo3::types::PyList::empty(py);
            for value in values {
                output.append(stat_integer_to_python(py, value)?)?;
            }
            output.into_py_any(py)
        }
        StatValue::FloatList(value) => value.into_py_any(py),
        StatValue::NumberList(value) => {
            let output = pyo3::types::PyList::empty(py);
            for value in value {
                let item = match value {
                    StatNumber::Int(value) => value.into_py_any(py)?,
                    StatNumber::BigInteger(value) => stat_integer_to_python(py, value)?,
                    StatNumber::Float(value) => value.into_py_any(py)?,
                };
                output.append(item)?;
            }
            output.into_py_any(py)
        }
        StatValue::ExtremaSingle(value) => value.into_py_any(py),
        StatValue::ExtremaList(value) => value.into_py_any(py),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_integer_to_python(py: Python<'_>, value: &pillow_rs::StatInteger) -> PyResult<Py<PyAny>> {
    let integer_type = py.get_type::<pyo3::types::PyInt>();
    Ok(integer_type.call1((value.to_hex(), 16))?.unbind())
}
