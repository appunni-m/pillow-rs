use super::PyImage;
use super::execution::{PyExecutionContext, route_from_context, route_pending_image};
use crate::errors::map_error;
use crate::inputs::{
    c_int_from_python, new_size_from_python, transform_data_from_python,
    transform_fill_after_size_from_python, transform_fill_preflight_from_python,
};
use pyo3::prelude::{Bound, Py, PyAny, PyResult, Python};
use pyo3::types::{PyAnyMethods, PyDict, PyDictMethods, PyTuple, PyTupleMethods};
use pyo3::{pyclass, pymethods};

#[pyclass(name = "_TransformPlan")]
pub(super) struct PyTransformPlan {
    destination: Option<pillow_rs::PreparedTransformOutput>,
}

impl PyTransformPlan {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn destination_mut(&mut self) -> PyResult<&mut pillow_rs::PreparedTransformOutput> {
        self.destination.as_mut().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("Transform plan has already been consumed")
        })
    }
}

#[pymethods]
impl PyTransformPlan {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn _clear_palette_for_wrapper_copy(&mut self) -> PyResult<()> {
        let destination = self.destination_mut()?;
        destination
            .clear_palette_for_wrapper_copy()
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn attach_palette(
        &mut self,
        data: &Bound<'_, PyAny>,
        rawmode: &str,
        palette_mode: Option<&str>,
    ) -> PyResult<()> {
        let data = data.extract::<Vec<u8>>()?;
        let model = palette_mode
            .map(super::palette::palette_model_from_python)
            .transpose()?;
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::Attach {
                data: &data,
                rawmode,
                model,
            })
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn commit_palette_alpha(&mut self) -> PyResult<()> {
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::CommitAlpha)
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn putpalettealpha(
        &mut self,
        index: &Bound<'_, PyAny>,
        alpha: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let index = index.extract::<i32>()?;
        let alpha = alpha.extract::<i32>()?;
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::PutAlpha { index, alpha })
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn putpalettealphas(&mut self, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let values = super::palette::palette_alpha_bytes(values)?;
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::PutAlphas(&values))
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn getpalette_with_input(&self, rawmode: &str) -> PyResult<Option<Vec<u8>>> {
        let destination = self.destination.as_ref().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("Transform plan has already been consumed")
        })?;
        destination.palette_with_input(rawmode).map_err(map_error)
    }
}

#[pyclass(name = "_TransformDataPlan", frozen)]
pub(super) struct PyTransformDataPlan {
    method: i32,
    data: Option<pillow_rs::TransformData>,
    resample: i32,
}

#[pyclass(name = "_TransformMeshState")]
pub(super) struct PyTransformMeshState {
    inner: Option<pillow_rs::TransformMeshAccumulator>,
}

impl PyTransformMeshState {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn destination_mut(&mut self) -> PyResult<&mut pillow_rs::TransformMeshAccumulator> {
        self.inner.as_mut().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("Transform mesh state has been consumed")
        })
    }
}

#[pymethods]
impl PyTransformMeshState {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn attach_palette(
        &mut self,
        data: &Bound<'_, PyAny>,
        rawmode: &str,
        palette_mode: Option<&str>,
    ) -> PyResult<()> {
        let data = data.extract::<Vec<u8>>()?;
        let model = palette_mode
            .map(super::palette::palette_model_from_python)
            .transpose()?;
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::Attach {
                data: &data,
                rawmode,
                model,
            })
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn commit_palette_alpha(&mut self) -> PyResult<()> {
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::CommitAlpha)
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn putpalettealpha(
        &mut self,
        index: &Bound<'_, PyAny>,
        alpha: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let index = index.extract::<i32>()?;
        let alpha = alpha.extract::<i32>()?;
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::PutAlpha { index, alpha })
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn putpalettealphas(&mut self, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let values = super::palette::palette_alpha_bytes(values)?;
        self.destination_mut()?
            .apply_palette_action(pillow_rs::TransformPaletteAction::PutAlphas(&values))
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    fn getpalette_with_input(&self, rawmode: &str) -> PyResult<Option<Vec<u8>>> {
        let destination = self.inner.as_ref().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("Transform mesh state has been consumed")
        })?;
        destination.palette_with_input(rawmode).map_err(map_error)
    }
}

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
fn validate_transform_resample_membership(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let supported = PyTuple::new(py, [0, 2, 3])?;
    if supported.contains(value)? {
        return Ok(());
    }

    let unusable = PyTuple::new(py, [4, 5, 1])?;
    let code = if unusable.contains(value)? {
        let names = PyDict::new(py);
        names.set_item(4, "Image.Resampling.BOX")?;
        names.set_item(5, "Image.Resampling.HAMMING")?;
        names.set_item(1, "Image.Resampling.LANCZOS")?;
        let name = names
            .as_any()
            .call_method1("__getitem__", (value,))?
            .extract::<String>()?;
        Some(match name.as_str() {
            "Image.Resampling.LANCZOS" => 1,
            "Image.Resampling.BOX" => 4,
            "Image.Resampling.HAMMING" => 5,
            _ => unreachable!("resampling name came from the local mapping"),
        })
    } else {
        None
    };
    let display = value.str()?.to_string();
    Err(map_error(pillow_rs::transform_resample_public_error(
        code, &display,
    )))
}

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
fn transform_mesh_resample_from_python_after_load(value: &Bound<'_, PyAny>) -> PyResult<i32> {
    let code = c_int_from_python(value)?;
    if matches!(code, 0 | 2 | 3) {
        return Ok(code);
    }
    let display = value.str()?.to_string();
    Err(map_error(pillow_rs::transform_resample_public_error(
        Some(code),
        &display,
    )))
}

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
fn transform_mesh_box_from_python(value: &Bound<'_, PyAny>) -> PyResult<(i64, i64, i64, i64)> {
    let mut coordinates = [0_i64; 4];
    for (index, coordinate) in coordinates.iter_mut().enumerate() {
        let item = value.get_item(index)?;
        *coordinate = i64::from(c_int_from_python(&item)?);
    }
    Ok((
        coordinates[0],
        coordinates[1],
        coordinates[2],
        coordinates[3],
    ))
}

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
fn transform_mesh_coefficients_from_python(value: &Bound<'_, PyAny>) -> PyResult<[f64; 8]> {
    let mut values = [0.0; 8];
    let mut items = value.try_iter()?;
    for value in &mut values {
        let item = items
            .next()
            .transpose()?
            .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("tuple index out of range"))?;
        *value = item.extract::<f64>()?;
    }
    Ok(values)
}

#[pymethods]
impl PyImage {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[pyo3(signature = (size, mode, fillcolor=None, execution_context=None))]
    fn _transform_prepare(
        slf: Py<Self>,
        size: &Bound<'_, PyAny>,
        mode: &Bound<'_, PyAny>,
        fillcolor: Option<&Bound<'_, PyAny>>,
        execution_context: Option<pyo3::PyRef<'_, PyExecutionContext>>,
        py: Python<'_>,
    ) -> PyResult<PyTransformPlan> {
        let mode_name = mode.extract::<String>()?;
        // The Python wrapper already ran Image.new's observable size checks
        // before fill callbacks. Convert the current sequence items once at
        // the native-constructor boundary, without repeating its comparisons.
        let output_size = new_size_from_python(size, py)?;
        let mode = pillow_rs::Mode::from_pillow_name(&mode_name)
            .or_else(|| pillow_rs::Mode::from_rust_name(&mode_name))
            .ok_or_else(|| {
                map_error(pillow_rs::PilError::ValueError(
                    "unrecognized image mode".into(),
                ))
            })?;
        let (pre_size_fill, deferred_fill) =
            transform_fill_preflight_from_python(py, fillcolor, mode)?;
        let deferred_fill = deferred_fill.as_ref().map(|fill| fill.bind(py));
        let pre_size_prepared = pre_size_fill
            .map(|fill| {
                let image = slf.bind(py).borrow();
                image
                    .inner
                    .prepare_transform_fill_for_mode(mode, Some(fill))
                    .map_err(map_error)
            })
            .transpose()?;
        let prepared = match pre_size_prepared {
            Some(prepared) => prepared,
            None => {
                let fill =
                    transform_fill_after_size_from_python(deferred_fill.or(fillcolor), mode)?;
                let image = slf.bind(py).borrow();
                image
                    .inner
                    .prepare_transform_fill_for_mode(mode, fill)
                    .map_err(map_error)?
            }
        };
        let route = route_from_context(execution_context, py);
        let execution_context = route.map(|route| route.context);
        let image = slf.bind(py).borrow();
        let source = route_pending_image(image.inner.clone(), route);
        drop(image);
        let destination = py
            .detach(move || {
                source.prepare_transform_output_public_with_context(
                    prepared,
                    output_size,
                    execution_context,
                )
            })
            .map_err(map_error)?;
        Ok(PyTransformPlan {
            destination: Some(destination),
        })
    }

    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    fn _transform_mesh_begin(
        slf: Py<Self>,
        mut plan: pyo3::PyRefMut<'_, PyTransformPlan>,
        py: Python<'_>,
    ) -> PyResult<PyTransformMeshState> {
        let destination = plan.destination.take().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("Transform plan has already been consumed")
        })?;
        drop(plan);
        let route = route_from_context(None, py);
        let image = slf.bind(py).borrow();
        let source = route_pending_image(image.inner.clone(), route);
        drop(image);
        py.detach(move || source.prepare_transform_mesh_from_output_public(destination))
            .map(|inner| PyTransformMeshState { inner: Some(inner) })
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    fn _transform_validate_filter(
        slf: Py<Self>,
        value: &Bound<'_, PyAny>,
        py: Python<'_>,
    ) -> PyResult<()> {
        let _keep_self_alive = slf;
        validate_transform_resample_membership(py, value)
    }

    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    fn _transform_mesh_record(
        slf: Py<Self>,
        mut state: pyo3::PyRefMut<'_, PyTransformMeshState>,
        box_coordinates: &Bound<'_, PyAny>,
        coefficients: &Bound<'_, PyAny>,
        resample: &Bound<'_, PyAny>,
        py: Python<'_>,
    ) -> PyResult<()> {
        let box_coordinates = transform_mesh_box_from_python(box_coordinates)?;
        let filter = match transform_mesh_resample_from_python_after_load(resample)? {
            0 => pillow_rs::ResampleFilter::Nearest,
            2 => pillow_rs::ResampleFilter::Bilinear,
            3 => pillow_rs::ResampleFilter::Bicubic,
            _ => unreachable!("validated mesh filter code"),
        };
        let coefficients = transform_mesh_coefficients_from_python(coefficients)?;
        // Python captures this PyImage before argument extraction. A
        // reentrant replacement is visible on the next record, whose mode is
        // checked against the accumulator's original output mode by the core.
        let route = route_from_context(None, py);
        let source = route_pending_image(slf.bind(py).borrow().inner.clone(), route);
        let mut accumulator = state.inner.take().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err(
                "Transform MESH state has already been consumed",
            )
        })?;
        let (accumulator, result) = py.detach(move || {
            let result = source.apply_transform_mesh_record_public(
                &mut accumulator,
                box_coordinates,
                coefficients,
                filter,
            );
            (accumulator, result)
        });
        state.inner = Some(accumulator);
        result.map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    fn _transform_mesh_finish(
        slf: Py<Self>,
        mut state: pyo3::PyRefMut<'_, PyTransformMeshState>,
        py: Python<'_>,
    ) -> PyResult<PyImage> {
        let _keep_self_alive = slf;
        let route = route_from_context(None, py);
        let accumulator = state.inner.take().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err(
                "Transform MESH state has already been consumed",
            )
        })?;
        py.detach(|| accumulator.finish())
            .map(|inner| PyImage {
                inner: route_pending_image(inner, route),
            })
            .map_err(map_error)
    }

    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    fn _transform_data(
        slf: Py<Self>,
        method: &Bound<'_, PyAny>,
        data: &Bound<'_, PyAny>,
        resample: &Bound<'_, PyAny>,
    ) -> PyResult<PyTransformDataPlan> {
        let _keep_self_alive = slf;
        // `_imaging._transform` parses method before resample and then
        // converts the coefficient sequence after the fixed arguments.
        let method = method.extract::<i32>()?;
        let resample = c_int_from_python(resample)?;
        let data = transform_data_from_python(Some(data))?;
        Ok(PyTransformDataPlan {
            method,
            data,
            resample,
        })
    }

    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    fn _transform_apply(
        slf: Py<Self>,
        mut plan: pyo3::PyRefMut<'_, PyTransformPlan>,
        data_plan: pyo3::PyRef<'_, PyTransformDataPlan>,
        py: Python<'_>,
    ) -> PyResult<PyImage> {
        let destination = plan.destination.take().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("Transform plan has already been consumed")
        })?;
        drop(plan);
        let method = data_plan.method;
        let data = data_plan.data.clone();
        let resample = data_plan.resample;
        drop(data_plan);
        let route = route_from_context(None, py);
        let image = slf.bind(py).borrow();
        let source = route_pending_image(image.inner.clone(), route);
        drop(image);
        py.detach(move || {
            source.transform_prepared_output_public(destination, method, data, resample)
        })
        .map(|inner| PyImage {
            inner: route_pending_image(inner, route),
        })
        .map_err(map_error)
    }
}
