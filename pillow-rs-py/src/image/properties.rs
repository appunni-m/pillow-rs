use crate::*;
use pyo3::pymethods;

#[pymethods]
impl PyImage {
    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
    #[getter]
    fn size(&mut self) -> PyResult<(u32, u32)> {
        self.inner.size().map_err(map_error)
    }

    #[getter]
    fn width(&mut self) -> PyResult<u32> {
        let (w, _) = self.inner.size().map_err(map_error)?;
        Ok(w)
    }

    #[getter]
    fn height(&mut self) -> PyResult<u32> {
        let (_, h) = self.inner.size().map_err(map_error)?;
        Ok(h)
    }

    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
    #[getter]
    fn mode(&mut self) -> PyResult<String> {
        let mode = self.inner.mode_identity().map_err(map_error)?;
        // NO_PILLOW_SUPPORT: expose exact Rust names for internal-only rasters.
        Ok(mode
            .pillow_name()
            .or_else(|| mode.rust_name())
            .unwrap_or("unknown")
            .to_owned())
    }

    // VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=pending
    #[getter]
    fn bands(&self) -> PyResult<usize> {
        self.inner
            .mode_identity()
            .map(|mode| mode.band_count())
            .map_err(map_error)
    }

    #[getter]
    fn readonly(&self) -> i32 {
        // The Python adapter copies buffer and array inputs into Rust-owned
        // pixel storage, so a loaded core image is always writable.
        0
    }

    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    fn _is_materialized(&self) -> bool {
        self.inner.is_materialized()
    }

    /// Reports whether this handle already owns a loaded raster.
    // VERIFY: source=reviewed@2027-01-02/loaded-handle-state; parity=pass@2027-01-02/native-arm64-load-lifecycle; benchmark=fail@2027-01-02/native-arm64-compositing-latency
    fn _is_loaded(&self) -> bool {
        matches!(
            self.inner,
            pillow_rs::Image::Loaded(_) | pillow_rs::Image::Paletted(_)
        )
    }

    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    fn _is_unloaded_encoded_source(&self) -> bool {
        self.inner.is_unloaded_encoded_source()
    }

    #[getter]
    fn format(&self) -> Option<String> {
        self.inner.format_name()
    }

    fn __repr__(&mut self) -> String {
        match self.inner.size() {
            Ok((w, h)) => {
                let mode = self.inner.mode().unwrap_or_else(|_| "?".into());
                let fmt = self.inner.format_name().unwrap_or_else(|| "Unknown".into());
                format!("<Image size={}x{} mode={} format={}>", w, h, mode, fmt)
            }
            Err(_) => "<Image [error loading]>".into(),
        }
    }
}
