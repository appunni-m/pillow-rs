use super::{Bound, PyAny, PyResult, PyTuple};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::types::{PyAnyMethods, PyTupleMethods, PyTypeMethods};

/// Parses ImagingCore's optional histogram range according to its storage type.
// VERIFY: source=reviewed@2027-01-02/histogram-range-errors; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=n/a
pub(crate) fn histogram_extrema_from_python(
    extrema: Option<&Bound<'_, PyAny>>,
    mode: pillow_rs::Mode,
    masked: bool,
) -> PyResult<Option<pillow_rs::HistogramExtrema>> {
    let Some(extrema) = extrema else {
        return Ok(None);
    };
    let parsed = match mode {
        pillow_rs::Mode::ImageI32 => {
            // ImagingCore clears range-parsing errors for I/F and reports the
            // same missing-range error for malformed or unrepresentable values.
            let (minimum, maximum) = integer_extrema(extrema).map_err(|_| missing_extrema())?;
            Some(pillow_rs::HistogramExtrema::ImageI32 { minimum, maximum })
        }
        pillow_rs::Mode::ImageF32 => {
            let (minimum, maximum) = float_extrema(extrema).map_err(|_| missing_extrema())?;
            Some(pillow_rs::HistogramExtrema::ImageF32 {
                minimum: minimum as f32,
                maximum: maximum as f32,
            })
        }
        pillow_rs::Mode::One
        | pillow_rs::Mode::ImageLuma8
        | pillow_rs::Mode::ImageLumaA8
        | pillow_rs::Mode::ImageLaPremultiplied8
        | pillow_rs::Mode::ImagePalette8
        | pillow_rs::Mode::ImagePaletteAlpha8
        | pillow_rs::Mode::ImageRgb8
        | pillow_rs::Mode::ImageRgba8
        | pillow_rs::Mode::ImageRgbPremultiplied8
        | pillow_rs::Mode::ImageRgbx8
        | pillow_rs::Mode::ImageCmyk8
        | pillow_rs::Mode::ImageYCbCr8
        | pillow_rs::Mode::ImageLab8
        | pillow_rs::Mode::ImageHsv8 => {
            // Pillow's UINT8 ImagingCore parser converts both values before
            // the histogram scan discards the range for these modes.
            let _ = integer_extrema(extrema)?;
            None
        }
        // Pillow's I;16 parser has no IMAGING_TYPE_I16 arm. It passes a null
        // range to the byte-prefix histogram path without coercing extrema.
        pillow_rs::Mode::ImageI16
        | pillow_rs::Mode::ImageI16L
        | pillow_rs::Mode::ImageI16B
        | pillow_rs::Mode::ImageI16N => None,
        _ => None,
    };
    if masked { Ok(None) } else { Ok(parsed) }
}

// VERIFY: source=reviewed@2027-01-02/histogram-range-errors; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=n/a
pub(crate) fn missing_extrema() -> pyo3::PyErr {
    PyValueError::new_err("min/max not given")
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
fn extrema_tuple<'py>(
    value: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let tuple = match value.cast::<PyTuple>() {
        Ok(tuple) => tuple,
        Err(_) => {
            let type_name = value.get_type().name()?;
            return Err(PyTypeError::new_err(format!(
                "argument 1 must be tuple, not {type_name}"
            )));
        }
    };
    if tuple.len() != 2 {
        return Err(PyTypeError::new_err(format!(
            "expected 2 values for extrema, got {}",
            tuple.len()
        )));
    }
    Ok((tuple.get_item(0)?, tuple.get_item(1)?))
}
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending

fn integer_extrema(value: &Bound<'_, PyAny>) -> PyResult<(i32, i32)> {
    let (minimum, maximum) = extrema_tuple(value)?;
    Ok((
        super::c_int_from_python(&minimum)?,
        super::c_int_from_python(&maximum)?,
    ))
}
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending

fn float_extrema(value: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
    let (minimum, maximum) = extrema_tuple(value)?;
    Ok((minimum.extract::<f64>()?, maximum.extract::<f64>()?))
}
