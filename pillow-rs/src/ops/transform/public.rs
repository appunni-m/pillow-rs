use super::{PreparedTransformFill, TransformData, TransformFill};
use crate::checked_dims::try_vec_with_capacity;
use crate::compute::pool_cpu::ops::transform::ops::{self, TransformRequest};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::{ResampleFilter, TransformMethod};
use crate::raster::{DynamicImage, Mode};

const TRANSFORM_RESAMPLE_GUIDANCE: &str = concat!(
    "Use Image.Resampling.NEAREST (0), Image.Resampling.BILINEAR (2) or ",
    "Image.Resampling.BICUBIC (3)"
);

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub(crate) fn parse_transform_resample(code: i32) -> Result<ResampleFilter, PilError> {
    match code {
        0 => Ok(ResampleFilter::Nearest),
        2 => Ok(ResampleFilter::Bilinear),
        3 => Ok(ResampleFilter::Bicubic),
        1 | 4 | 5 | 6 | 7 => {
            // Pillow distinguishes known resize-only filters from an
            // unknown integer in Image.transform's public error contract.
            Err(transform_resample_public_error(
                Some(code),
                &code.to_string(),
            ))
        }
        // Image.transform has a narrower public filter contract than resize;
        // Pillow reports only its three accepted filters here.
        other => Err(transform_resample_public_error(
            Some(other),
            &other.to_string(),
        )),
    }
}

pub(crate) fn validate_transform_resample_filter(filter: ResampleFilter) -> Result<(), PilError> {
    let code = match filter {
        ResampleFilter::Nearest => 0,
        ResampleFilter::Lanczos => 1,
        ResampleFilter::Bilinear => 2,
        ResampleFilter::Bicubic => 3,
        ResampleFilter::Box => 4,
        ResampleFilter::Hamming => 5,
        ResampleFilter::Mks2013 => 6,
        ResampleFilter::Mks2021 => 7,
    };
    parse_transform_resample(code).map(|_| ())
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn public_transform_filter(mode: Mode, requested: ResampleFilter) -> ResampleFilter {
    // Pillow's public Image.transform forces nearest for modes 1 and P after
    // validating the requested filter. PA keeps the requested filter.
    if matches!(mode, Mode::One | Mode::ImagePalette8) {
        ResampleFilter::Nearest
    } else {
        requested
    }
}

/// Formats a Pillow `Image.transform` resampling error using the host value's
/// display text while keeping the public contract in the Rust core.
pub fn transform_resample_public_error(code: Option<i32>, display: &str) -> PilError {
    let Some(code) = code else {
        return PilError::ValueError(format!(
            "Unknown resampling filter ({display}). {TRANSFORM_RESAMPLE_GUIDANCE}"
        ));
    };
    match code {
        1 | 4 | 5 | 6 | 7 => {
            let name = match code {
                1 => "Image.Resampling.LANCZOS",
                4 => "Image.Resampling.BOX",
                5 => "Image.Resampling.HAMMING",
                6 => "Image.Resampling.MKS2013",
                7 => "Image.Resampling.MKS2021",
                _ => unreachable!(),
            };
            PilError::ValueError(format!(
                "{name} ({display}) cannot be used. {TRANSFORM_RESAMPLE_GUIDANCE}"
            ))
        }
        _ => PilError::ValueError(format!(
            "Unknown resampling filter ({display}). {TRANSFORM_RESAMPLE_GUIDANCE}"
        )),
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn flatten_mesh_data(items: &[(Vec<f64>, Vec<f64>)]) -> Result<Vec<f64>, PilError> {
    let mut flat = try_vec_with_capacity(items.len().saturating_mul(12))?;
    for (bbox, quad) in items {
        if bbox.len() != 4 {
            return Err(PilError::IndexError("tuple index out of range".into()));
        }
        if quad.len() != 8 {
            return Err(PilError::IndexError("tuple index out of range".into()));
        }
        flat.extend_from_slice(bbox);
        flat.extend_from_slice(quad);
    }
    Ok(flat)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn flatten_raw_mesh_data(items: &[Vec<Vec<f64>>]) -> Result<Vec<f64>, PilError> {
    let mut flat = try_vec_with_capacity(items.len().saturating_mul(12))?;
    for item in items {
        if item.len() != 2 {
            let message = if item.len() < 2 {
                format!(
                    "not enough values to unpack (expected 2, got {})",
                    item.len()
                )
            } else {
                "too many values to unpack (expected 2)".into()
            };
            return Err(PilError::ValueError(message));
        }
        let bbox = &item[0];
        let quad = &item[1];
        if bbox.len() != 4 {
            return Err(PilError::IndexError("tuple index out of range".into()));
        }
        if quad.len() != 8 {
            return Err(PilError::IndexError("tuple index out of range".into()));
        }
        flat.extend_from_slice(bbox);
        flat.extend_from_slice(quad);
    }
    Ok(flat)
}

fn preflight_transform_data(
    method: i32,
    size: (u32, u32),
    data: Option<&TransformData>,
) -> Result<bool, PilError> {
    match method {
        0 => require_affine_data(data).map(|_| false),
        1 => {
            let extent = require_affine_data(data)?;
            validate_extent_data(extent, size).map(|_| false)
        }
        2 | 3 => {
            let data = require_affine_data(data)?;
            if data.len() < 8 {
                return if method == 2 {
                    Err(PilError::ValueError(
                        "wrong number of matrix entries".into(),
                    ))
                } else {
                    Err(PilError::IndexError("tuple index out of range".into()))
                };
            }
            Ok(false)
        }
        4 => preflight_mesh_data(data),
        _ => Err(PilError::ValueError("unknown transformation method".into())),
    }
}

fn require_affine_data(data: Option<&TransformData>) -> Result<&[f64], PilError> {
    match data {
        Some(TransformData::Affine(values)) => Ok(values),
        _ => Err(PilError::ValueError("missing method data".into())),
    }
}

fn validate_extent_data(extent: &[f64], size: (u32, u32)) -> Result<(), PilError> {
    if extent.len() != 4 {
        let message = if extent.len() < 4 {
            format!(
                "not enough values to unpack (expected 4, got {})",
                extent.len()
            )
        } else {
            "too many values to unpack (expected 4)".into()
        };
        return Err(PilError::ValueError(message));
    }
    if size.0 == 0 || size.1 == 0 {
        return Err(PilError::ZeroDivisionError("division by zero".into()));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn quad_coefficients(size: (u32, u32), corners: &[f64]) -> Result<[f64; 8], PilError> {
    if size.0 == 0 || size.1 == 0 {
        return Err(PilError::ZeroDivisionError("division by zero".into()));
    }
    let x0 = corners[0];
    let y0 = corners[1];
    let inverse_width = 1.0 / f64::from(size.0);
    let inverse_height = 1.0 / f64::from(size.1);
    Ok([
        x0,
        (corners[6] - x0) * inverse_width,
        (corners[2] - x0) * inverse_height,
        (corners[4] - corners[2] - corners[6] + x0) * inverse_width * inverse_height,
        y0,
        (corners[7] - y0) * inverse_width,
        (corners[3] - y0) * inverse_height,
        (corners[5] - corners[3] - corners[7] + y0) * inverse_width * inverse_height,
    ])
}

fn preflight_mesh_data(data: Option<&TransformData>) -> Result<bool, PilError> {
    match data {
        Some(TransformData::Mesh(items)) => {
            // The first record is unpacked before Pillow checks its filter;
            // later records follow the first quad's transform call.
            if let Some((bbox, quad)) = items.first() {
                validate_mesh_pair(bbox, quad)?;
            }
            Ok(items.is_empty())
        }
        Some(TransformData::RawMesh(items)) => {
            if let Some(item) = items.first() {
                if item.len() != 2 {
                    let message = if item.len() < 2 {
                        format!(
                            "not enough values to unpack (expected 2, got {})",
                            item.len()
                        )
                    } else {
                        "too many values to unpack (expected 2)".into()
                    };
                    return Err(PilError::ValueError(message));
                }
                validate_mesh_pair(&item[0], &item[1])?;
            }
            Ok(items.is_empty())
        }
        Some(TransformData::Affine(values)) if values.is_empty() => Ok(true),
        Some(TransformData::Affine(_)) => Err(PilError::TypeError(
            "cannot unpack non-iterable int object".into(),
        )),
        Some(TransformData::Mapping) => Err(PilError::ValueError(
            "too many values to unpack (expected 2)".into(),
        )),
        Some(TransformData::Text(value)) if value.is_empty() => Ok(true),
        Some(TransformData::Text(_)) => Err(PilError::ValueError(
            "not enough values to unpack (expected 2, got 1)".into(),
        )),
        Some(TransformData::Invalid(type_name)) => Err(PilError::TypeError(format!(
            "'{type_name}' object is not iterable"
        ))),
        None => Err(PilError::ValueError("missing method data".into())),
    }
}

fn validate_mesh_pair(bbox: &[f64], quad: &[f64]) -> Result<(), PilError> {
    if bbox.len() != 4 || quad.len() != 8 {
        return Err(PilError::IndexError("tuple index out of range".into()));
    }
    Ok(())
}

/// Reusable output and routing state for Pillow's per-record MESH execution.
#[doc(hidden)]
pub struct TransformMeshAccumulator {
    pub(super) output: Image,
    prepared: PreparedTransformFill,
    size: (u32, u32),
    pub(super) context: ExecutionContext,
    source_scratch: Vec<u8>,
    source_lanes: Vec<u8>,
    output_lanes: Option<Vec<u8>>,
    i16_output_plane: Option<Vec<u8>>,
}

/// Exact-mode destination allocated before the host evaluates method data.
#[doc(hidden)]
pub struct PreparedTransformOutput {
    pub(super) output: Image,
    prepared: PreparedTransformFill,
    size: (u32, u32),
    pub(super) context: ExecutionContext,
}

impl PreparedTransformOutput {
    /// Clears the constructor palette after Python copied a source palette object.
    // VERIFY: source=reviewed@2027-01-01/transform-palette; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn clear_palette_for_wrapper_copy(&mut self) -> Result<(), PilError> {
        self.output.set_indexed_output_palette(
            Vec::new(),
            None,
            Some(crate::image::PaletteData::Rgb),
        )
    }
}

impl TransformMeshAccumulator {
    /// Returns the allocated destination image after the streamed records run.
    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    pub fn finish(mut self) -> Result<Image, PilError> {
        let mode = self.prepared.mode;
        let output = output_dynamic_mut(&mut self.output)?;
        ops::finish_mesh_records(mode, output, self.i16_output_plane.as_deref())?;
        crate::compute::pool_cpu::ops::transform::helpers::hidden_lanes::attach_mesh_output(
            output,
            self.output_lanes,
        )?;
        Ok(self.output)
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=pending; parity=pending; benchmark=pending
fn output_dynamic_mut(image: &mut Image) -> Result<&mut DynamicImage, PilError> {
    match image {
        Image::Loaded(data) => crate::image::try_make_dynamic_image_mut(&mut data.image),
        Image::Paletted(data) => Ok(&mut data.indices),
        _ => Err(PilError::InternalError(
            "Transform MESH destination was not allocated as a raster".into(),
        )),
    }
}

impl Image {
    /// Applies a transform after host values have been converted to neutral
    /// Rust inputs. Rust callers provide raw QUAD corners; the host-prepared
    /// output API accepts Pillow-normalized QUAD coefficients instead.
    ///
    /// Methods `0` through `4` cover affine, extent, perspective, quad, and
    /// mesh transforms. Resampling is parsed and retained in the core pipeline
    /// so the selected backend observes the public Pillow filter.
    ///
    /// Pillow's `fill` argument is unused for these built-in transform methods;
    /// `fillcolor` controls pixels outside the transformed area. Keep `_fill`
    /// at this boundary because the host binding forwards Pillow's signature.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    pub fn transform_public(
        &self,
        size: (u32, u32),
        method: i32,
        data: Option<TransformData>,
        resample: i32,
        _fill: i32,
        fillcolor: Option<TransformFill>,
    ) -> Result<Image, PilError> {
        let mode = self.mode_identity()?;
        let prepared = self.prepare_transform_fill_for_mode(mode, fillcolor)?;
        self.transform_prepared_public(prepared, size, method, data, resample, _fill)
    }

    /// Resolves a transform destination fill after the wrapper has captured
    /// the output mode and before it evaluates method data callbacks.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_transform_fill_for_mode(
        &self,
        mode: Mode,
        fillcolor: Option<TransformFill>,
    ) -> Result<PreparedTransformFill, PilError> {
        let fill_is_none = fillcolor.is_none();
        let (fill, palette_fill, palette) = super::fill::public_transform_fill(fillcolor, mode)?;
        Ok(PreparedTransformFill {
            mode,
            fill,
            palette_fill,
            palette,
            fill_is_none,
        })
    }

    /// Allocates the MESH destination and captures its backend and architecture route.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_transform_mesh_public(
        &self,
        prepared: PreparedTransformFill,
        size: (u32, u32),
    ) -> Result<TransformMeshAccumulator, PilError> {
        let destination = self.prepare_transform_output_public(prepared, size)?;
        self.prepare_transform_mesh_from_output_public(destination)
    }

    /// Allocates an exact-mode destination and captures its backend/architecture context.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_transform_output_public(
        &self,
        prepared: PreparedTransformFill,
        size: (u32, u32),
    ) -> Result<PreparedTransformOutput, PilError> {
        self.prepare_transform_output_public_with_context(prepared, size, None)
    }

    /// Allocates a Transform destination with the host wrapper's captured route.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_transform_output_public_with_context(
        &self,
        prepared: PreparedTransformFill,
        size: (u32, u32),
        execution_context: Option<crate::compute::ExecutionContext>,
    ) -> Result<PreparedTransformOutput, PilError> {
        // The Pillow wrapper supplies its visible output mode. A source/output
        // mismatch is observable only when a nonempty transform reaches the
        // kernel; empty MESH therefore still returns this allocated mode.
        // Pillow's public Image.new contract permits zero-sized images. The
        // wrapper calls a method object's getdata() first; allocate here before
        // built-in method-data shaping and let the prepared strategy handle it.
        crate::checked_dims::CheckedDims::new_allow_empty(size.0, size.1, 1)?;
        let output = empty_transform_output(
            self,
            prepared.mode,
            size,
            prepared.fill,
            prepared.palette_fill,
            prepared.palette.as_deref(),
            false,
        )?;
        let (_, routed_context) = self.cpu_arch_execution_route_advisory();
        let context = execution_context.unwrap_or(routed_context);
        Ok(PreparedTransformOutput {
            output,
            prepared,
            size,
            context,
        })
    }

    /// Starts a MESH accumulator from the destination allocated before callbacks.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_transform_mesh_from_output_public(
        &self,
        destination: PreparedTransformOutput,
    ) -> Result<TransformMeshAccumulator, PilError> {
        // Defer source/output mode comparison until a record is executed.
        // Pillow does not call its core transform for an empty MESH iterable.
        let mut output = destination.output;
        let output_lanes = {
            let output = output_dynamic_mut(&mut output)?;
            crate::compute::pool_cpu::ops::transform::helpers::hidden_lanes::initialize_mesh_output(
                output,
            )?
        };
        Ok(TransformMeshAccumulator {
            output,
            prepared: destination.prepared,
            size: destination.size,
            context: destination.context,
            source_scratch: Vec::new(),
            source_lanes: Vec::new(),
            output_lanes,
            i16_output_plane: None,
        })
    }

    /// Applies one QUAD-shaped MESH record to the reusable destination.
    // VERIFY: source=reviewed@2027-01-01/transform-palette; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn apply_transform_mesh_record_public(
        &self,
        accumulator: &mut TransformMeshAccumulator,
        box_coordinates: (i64, i64, i64, i64),
        coefficients: [f64; 8],
        filter: ResampleFilter,
    ) -> Result<(), PilError> {
        let mode = accumulator.prepared.mode;
        let source = self.materialized_shared_for_ops()?;
        if source.mode() != mode {
            return Err(PilError::ValueError("image has wrong mode".into()));
        }
        let filter = public_transform_filter(mode, filter);
        let mut data = [0.0; 12];
        data[..4].copy_from_slice(&[
            box_coordinates.0 as f64,
            box_coordinates.1 as f64,
            box_coordinates.2 as f64,
            box_coordinates.3 as f64,
        ]);
        data[4..].copy_from_slice(&coefficients);
        let method = TransformMethod::Mesh;
        let request = TransformRequest {
            width: accumulator.size.0,
            height: accumulator.size.1,
            method: &method,
            data: &data,
            filter,
            fill: accumulator
                .prepared
                .palette_fill
                .map(|index| (index, 0, 0, 255))
                .or(Some(accumulator.prepared.fill)),
            fill_is_none: accumulator.prepared.fill_is_none,
        };
        let prepared = ops::prepare(source.as_ref(), request, &accumulator.context)?;
        let selection = *prepared.selection();
        crate::compute::begin_pipeline_operation_telemetry("Transform");
        crate::compute::record_pipeline_operation_selection(&selection);
        crate::compute::record_pipeline_operation_path("cpu");
        let result = (|| {
            let output = output_dynamic_mut(&mut accumulator.output)?;
            prepared.apply_mesh_record(
                output,
                box_coordinates,
                coefficients,
                &mut accumulator.source_scratch,
                &mut accumulator.i16_output_plane,
            )?;
            crate::compute::pool_cpu::ops::transform::helpers::hidden_lanes::apply_mesh_record(
                source.as_ref(),
                output,
                request,
                box_coordinates,
                coefficients,
                &selection,
                &mut accumulator.output_lanes,
                &mut accumulator.source_lanes,
            )
        })();
        crate::compute::finish_pipeline_operation_telemetry();
        result?;
        if matches!(mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
            && self.has_attached_palette()
        {
            accumulator.output.replace_palette_state_from(self)?;
        }
        Ok(())
    }

    /// Executes the built-in Transform method with a previously resolved fill.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn transform_prepared_public(
        &self,
        prepared: PreparedTransformFill,
        size: (u32, u32),
        method: i32,
        data: Option<TransformData>,
        resample: i32,
        _fill: i32,
    ) -> Result<Image, PilError> {
        if !matches!(method, 0..=4) {
            return Err(PilError::ValueError("unknown transformation method".into()));
        }
        // Validate typed method data before the filter, matching the wrapper's
        // method-specific preparation order without executing any image work.
        let empty_mesh = preflight_transform_data(method, size, data.as_ref())?;
        // Pillow only checks a mesh filter from inside per-quad execution.
        let requested_filter = if empty_mesh {
            ResampleFilter::Nearest
        } else {
            parse_transform_resample(resample)?
        };
        if !empty_mesh && self.mode_identity()? != prepared.mode {
            return Err(PilError::ValueError("image has wrong mode".into()));
        }
        let mode = prepared.mode;
        // Pillow's public Image.transform forces nearest sampling for modes 1
        // and P after it validates the requested filter. Keep the operation
        // palette-safe so materializing P does not expand it into RGB first.
        let filter = public_transform_filter(mode, requested_filter);
        let fill_palette = prepared.palette;
        let source_palette_attached = self.has_attached_palette();
        let output = self.apply_public_transform_method(
            size,
            method,
            data,
            prepared.fill,
            prepared.palette_fill,
            filter,
            prepared.fill_is_none,
        )?;
        if mode == Mode::ImagePalette8
            && !source_palette_attached
            && let Some(palette) = fill_palette
        {
            let mut output = output;
            output.set_indexed_output_palette(
                palette,
                None,
                Some(crate::image::PaletteData::Rgb),
            )?;
            return Ok(output);
        }
        Ok(output)
    }

    /// Executes normalized non-MESH host Transform data into a destination
    /// prepared before Python method-data callbacks ran. QUAD data arrives as
    /// coefficients after Pillow's observable Python arithmetic.
    // VERIFY: source=reviewed@2027-01-01/transform-palette; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn transform_prepared_output_public(
        &self,
        mut destination: PreparedTransformOutput,
        method: i32,
        data: Option<TransformData>,
        resample: i32,
    ) -> Result<Image, PilError> {
        if !matches!(method, 0 | 2 | 3) {
            return Err(PilError::ValueError("unknown transformation method".into()));
        }
        preflight_transform_data(method, destination.size, data.as_ref())?;
        let filter = parse_transform_resample(resample)?;
        let mode = destination.prepared.mode;
        if self.mode_identity()? != mode {
            return Err(PilError::ValueError("image has wrong mode".into()));
        }
        let Some(TransformData::Affine(coefficients)) = data else {
            return Err(PilError::ValueError("missing method data".into()));
        };
        let (transform_method, request_data) = match method {
            0 => (TransformMethod::Affine, coefficients.as_slice()),
            2 => (TransformMethod::Perspective, &coefficients[..8]),
            3 => {
                // The Python Image.transform boundary already computed QUAD
                // coefficients using its observable sequence/numeric protocol.
                // Treating them as corners and converting again changes the map.
                (TransformMethod::Quad, &coefficients[..8])
            }
            _ => unreachable!("non-MESH method was validated"),
        };
        let filter = public_transform_filter(mode, filter);
        let request = TransformRequest {
            width: destination.size.0,
            height: destination.size.1,
            method: &transform_method,
            data: request_data,
            filter,
            fill: destination
                .prepared
                .palette_fill
                .map(|index| (index, 0, 0, 255))
                .or(Some(destination.prepared.fill)),
            fill_is_none: destination.prepared.fill_is_none,
        };
        let source = self.materialized_shared_for_ops()?;
        if source.mode() != mode {
            return Err(PilError::ValueError("image has wrong mode".into()));
        }
        let prepared = ops::prepare(source.as_ref(), request, &destination.context)?;
        let selection = *prepared.selection();
        crate::compute::begin_pipeline_operation_telemetry("Transform");
        crate::compute::record_pipeline_operation_selection(&selection);
        let path = match selection.implementation.architecture {
            Architecture::Default => "cpu",
            _ => "vector",
        };
        crate::compute::record_pipeline_operation_path(path);
        let result = (|| {
            let output = output_dynamic_mut(&mut destination.output)?;
            prepared.execute_into(output)
        })();
        crate::compute::finish_pipeline_operation_telemetry();
        result?;
        if matches!(mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
            && self.has_attached_palette()
        {
            destination.output.replace_palette_state_from(self)?;
        }
        Ok(destination.output)
    }

    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn apply_public_transform_method(
        &self,
        size: (u32, u32),
        method: i32,
        data: Option<TransformData>,
        fill: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        match method {
            0 => self.transform_public_affine_method(
                size,
                data,
                fill,
                palette_fill,
                filter,
                fill_is_none,
            ),
            1 => self.transform_public_extent_method(
                size,
                data,
                fill,
                palette_fill,
                filter,
                fill_is_none,
            ),
            2 | 3 => self.transform_public_projective_method(
                size,
                method,
                data,
                fill,
                palette_fill,
                filter,
                fill_is_none,
            ),
            4 => transform_public_mesh(self, size, data, fill, palette_fill, filter, fill_is_none),
            _ => Err(PilError::ValueError("unknown transformation method".into())),
        }
    }

    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn transform_public_affine_method(
        &self,
        size: (u32, u32),
        data: Option<TransformData>,
        fill: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        let Some(TransformData::Affine(matrix)) = data else {
            return Err(PilError::ValueError("missing method data".into()));
        };
        // Keep the public Pillow path on the same core entry points exposed
        // for direct Rust callers. Palette scalar fills retain their index,
        // while tuple/name fills resolve to palette index zero through the
        // same helper.
        if let Some(index) = palette_fill {
            self.transform_affine_palette_index_with_filter(
                size,
                &matrix,
                index,
                filter,
                fill_is_none,
            )
        } else {
            self.transform_affine_with_palette_fill(size, &matrix, fill, None, filter, fill_is_none)
        }
    }

    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    // VERIFY: source=reviewed@2026-12-07; allocation=removed; parity=pending; benchmark=pending
    fn transform_public_extent_method(
        &self,
        size: (u32, u32),
        data: Option<TransformData>,
        fill: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        let Some(TransformData::Affine(extent)) = data else {
            return Err(PilError::ValueError("missing method data".into()));
        };
        let [x0, y0, x1, y1] = extent.as_slice() else {
            let message = if extent.len() < 4 {
                format!(
                    "not enough values to unpack (expected 4, got {})",
                    extent.len()
                )
            } else {
                "too many values to unpack (expected 4)".into()
            };
            return Err(PilError::ValueError(message));
        };
        // Pillow's EXTENT method maps each destination pixel back into the
        // requested source rectangle. Express that mapping through the same
        // affine pipeline so mode, fill, and lazy execution remain shared.
        let matrix = [
            (x1 - x0) / f64::from(size.0),
            0.0,
            *x0,
            0.0,
            (y1 - y0) / f64::from(size.1),
            *y0,
        ];
        self.transform_affine_with_palette_fill(
            size,
            &matrix,
            fill,
            palette_fill,
            filter,
            fill_is_none,
        )
    }

    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    fn transform_public_projective_method(
        &self,
        size: (u32, u32),
        method: i32,
        data: Option<TransformData>,
        fill: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        let Some(TransformData::Affine(data)) = data else {
            return Err(PilError::ValueError("missing method data".into()));
        };
        if data.len() < 8 {
            return if method == 2 {
                Err(PilError::ValueError(
                    "wrong number of matrix entries".into(),
                ))
            } else {
                Err(PilError::IndexError("tuple index out of range".into()))
            };
        }
        if method == 2 {
            self.transform_perspective_with_palette_fill(
                size,
                &data[..8],
                fill,
                palette_fill,
                filter,
                fill_is_none,
            )
        } else {
            let coefficients = quad_coefficients(size, &data[..8])?;
            self.transform_quad_with_palette_fill(
                size,
                &coefficients,
                fill,
                palette_fill,
                filter,
                fill_is_none,
            )
        }
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn empty_transform_output_for_source(
    image: &Image,
    size: (u32, u32),
    fill: (u8, u8, u8, u8),
    palette_fill: Option<u8>,
) -> Result<Image, PilError> {
    let mode = image.mode_identity()?;
    empty_transform_output(image, mode, size, fill, palette_fill, None, true)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn transform_public_mesh(
    image: &Image,
    size: (u32, u32),
    data: Option<TransformData>,
    fill: (u8, u8, u8, u8),
    palette_fill: Option<u8>,
    filter: ResampleFilter,
    fill_is_none: bool,
) -> Result<Image, PilError> {
    let data = match data {
        Some(TransformData::Mesh(items)) if items.is_empty() => {
            return empty_transform_output_for_source(image, size, fill, palette_fill);
        }
        Some(TransformData::Mesh(items)) => flatten_mesh_data(&items)?,
        Some(TransformData::RawMesh(items)) if items.is_empty() => {
            return empty_transform_output_for_source(image, size, fill, palette_fill);
        }
        Some(TransformData::RawMesh(items)) => flatten_raw_mesh_data(&items)?,
        Some(TransformData::Affine(items)) if items.is_empty() => {
            return empty_transform_output_for_source(image, size, fill, palette_fill);
        }
        Some(TransformData::Affine(_)) => {
            return Err(PilError::TypeError(
                "cannot unpack non-iterable int object".into(),
            ));
        }
        Some(TransformData::Text(value)) if value.is_empty() => {
            return empty_transform_output_for_source(image, size, fill, palette_fill);
        }
        Some(TransformData::Mapping) => {
            return Err(PilError::ValueError(
                "too many values to unpack (expected 2)".into(),
            ));
        }
        Some(TransformData::Text(_)) => {
            return Err(PilError::ValueError(
                "not enough values to unpack (expected 2, got 1)".into(),
            ));
        }
        Some(TransformData::Invalid(type_name)) => {
            return Err(PilError::TypeError(format!(
                "'{type_name}' object is not iterable"
            )));
        }
        None => return Err(PilError::ValueError("missing method data".into())),
    };
    image.transform_mesh_with_filter(size, data, fill, filter, fill_is_none)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn empty_transform_output(
    image: &Image,
    mode: crate::raster::Mode,
    size: (u32, u32),
    fill: (u8, u8, u8, u8),
    palette_fill: Option<u8>,
    fill_palette: Option<&[u8]>,
    copy_source_palette: bool,
) -> Result<Image, PilError> {
    if mode == crate::raster::Mode::ImagePalette8 {
        let source_palette_attached = copy_source_palette && image.has_attached_palette();
        if source_palette_attached {
            let mut output = Image::new_palette_index_from_source(
                image,
                size.0,
                size.1,
                palette_fill.unwrap_or(fill.0),
            )?;
            image.copy_derived_metadata_to(&mut output)?;
            return Ok(output);
        }
        if let Some(fill_palette) = fill_palette {
            if fill_palette.len() != 3 || palette_fill.unwrap_or(fill.0) != 0 {
                return Err(PilError::InternalError(
                    "Transform P fill palette did not resolve to one RGB entry".into(),
                ));
            }
            let index = palette_fill.unwrap_or(fill.0);
            let mut output = Image::try_new_palette_index(size.0, size.1, index)?;
            let mut palette = try_vec_with_capacity(3)?;
            palette.extend_from_slice(fill_palette);
            output.set_indexed_output_palette(
                palette,
                None,
                Some(crate::image::PaletteData::Rgb),
            )?;
            image.copy_derived_metadata_to(&mut output)?;
            return Ok(output);
        }
        let mut output =
            Image::try_new_palette_index(size.0, size.1, palette_fill.unwrap_or(fill.0))?;
        image.copy_derived_metadata_to(&mut output)?;
        return Ok(output);
    }
    // Transform normalizes two-band fill to `(luma, alpha, 0, 0)` for kernels,
    // while Image.new stores its alpha in the fourth slot.
    let image_fill = if matches!(
        mode,
        crate::raster::Mode::ImageLumaA8
            | crate::raster::Mode::ImageLaPremultiplied8
            | crate::raster::Mode::ImagePaletteAlpha8
    ) {
        (fill.0, 0, 0, fill.1)
    } else {
        fill
    };
    let mut output = Image::new(size.0, size.1, mode, image_fill)?;
    if copy_source_palette
        && mode == crate::raster::Mode::ImagePaletteAlpha8
        && let Image::Loaded(data) = &mut output
    {
        // PA stores its alpha with each pixel but keeps the RGB palette as
        // image metadata. Transform allocates a fresh raster and retains that
        // metadata just as Pillow's Image.transform does.
        data.palette = image.try_palette()?;
        data.palette_alpha = image.palette_alpha();
    }
    image.copy_derived_metadata_to(&mut output)?;
    Ok(output)
}
