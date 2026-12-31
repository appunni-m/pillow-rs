//! Pillow-compatible geometric transforms and integer reduction.

use crate::compute::registry::support::{
    OperationId, PaletteKnowledge, RequestFacts, StrategyInputs,
};
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::{PipelineOp, ResampleFilter, TransformMethod};
use crate::raster::Mode;

mod fill;
mod palette;
mod public;
pub(crate) use fill::public_transform_fill;
pub(crate) use public::parse_transform_resample;
pub(crate) use public::validate_transform_resample_filter;
pub use public::{
    PreparedTransformOutput, TransformMeshAccumulator, transform_resample_public_error,
};

/// Palette mutation performed at the public Transform destination load boundary.
#[doc(hidden)]
pub enum TransformPaletteAction<'a> {
    /// Attach the wrapper palette bytes without loading source pixels.
    Attach {
        /// Palette bytes returned by the wrapper palette object.
        data: &'a [u8],
        /// Raw byte layout returned by the wrapper palette object.
        rawmode: &'a str,
        /// Public palette color model.
        model: Option<crate::image::PaletteModel>,
    },
    /// Commit alpha encoded in a raw LA/PA palette.
    CommitAlpha,
    /// Apply one transparency index and alpha value.
    PutAlpha {
        /// Palette index to modify.
        index: i32,
        /// Alpha value to store.
        alpha: i32,
    },
    /// Apply a byte-prefix transparency table.
    PutAlphas(&'a [u8]),
}

/// Host-neutral transform data after the binding has performed only Python
/// sequence extraction.
#[derive(Debug, Clone)]
pub enum TransformData {
    /// Six affine coefficients in Pillow order.
    Affine(Vec<f64>),
    /// `(bbox, quad)` mesh records before core validation and flattening.
    Mesh(Vec<(Vec<f64>, Vec<f64>)>),
    /// Nested mesh records whose item arity still belongs to core validation.
    RawMesh(Vec<Vec<Vec<f64>>>),
    /// A mapping supplied where mesh records are expected without key payloads.
    Mapping,
    /// A string supplied where Pillow expects mesh data. Empty strings are
    /// empty meshes; non-empty characters produce the unpacking error.
    Text(String),
    /// A value that could not be interpreted as affine or mesh data.
    Invalid(String),
}

/// Host-neutral fill-color input for public `Image.transform` calls.
#[derive(Debug, Clone)]
pub enum TransformFill {
    /// A scalar Pillow fill value.
    Scalar(i64),
    /// Integer tuple components interpreted according to the destination mode.
    Components(Vec<i64>),
    /// Integer RGB(A) components for mode `P`, retaining arbitrary-width
    /// Python integers until palette byte validation.
    #[doc(hidden)]
    PaletteComponents(Vec<crate::image::PaletteColorComponent>),
    /// A named/hex color that must be parsed by core.
    Name(String),
    /// A sequence whose components are not integers.
    FloatingComponents(Vec<f64>),
    /// A scalar real value, accepted by mode F.
    FloatingScalar(f64),
    /// A Python list, which Pillow does not unwrap as a color tuple.
    InvalidList,
    /// An object that is not a supported fill representation.
    Invalid,
}

/// Mode-resolved destination fill staged before Transform data callbacks.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct PreparedTransformFill {
    mode: Mode,
    fill: (u8, u8, u8, u8),
    palette_fill: Option<u8>,
    palette: Option<Vec<u8>>,
    fill_is_none: bool,
}

/// Host-neutral factor input for the public `Image.reduce` method.
#[derive(Debug, Clone)]
pub enum ReduceFactor {
    /// A single factor applied to both axes.
    Scalar(i64),
    /// A factor sequence supplied by the caller.
    Sequence(Vec<i64>),
    /// A factor sequence with a different arity, before item conversion.
    SequenceLength {
        /// Number of coordinates supplied by the caller.
        length: usize,
    },
    /// A factor sequence whose items are not integers.
    FloatingSequence(Vec<f64>),
    /// A value that could not be represented as an integer or sequence.
    Invalid(String),
}

/// Host-neutral optional crop input for the public `Image.reduce` method.
#[derive(Debug, Clone)]
pub enum ReduceBox {
    /// Crop coordinates in Pillow order `(left, upper, right, lower)`.
    Sequence(Vec<i64>),
    /// A box sequence with a different arity, before item conversion.
    SequenceLength {
        /// Number of matrix coefficients supplied by the caller.
        length: usize,
    },
    /// A value that could not be represented as a coordinate sequence.
    Invalid,
    /// A value with a known host type that is not a coordinate sequence.
    InvalidType(String),
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn reduce_c_int(value: i64) -> Result<i32, PilError> {
    i32::try_from(value).map_err(|_| {
        PilError::OverflowError(if value < 0 {
            "signed integer is less than minimum".into()
        } else {
            "signed integer is greater than maximum".into()
        })
    })
}

// VERIFY: source=reviewed@2026-12-14; allocation=removed; parity=pending; benchmark=pending
fn parse_reduce_factors(factor: ReduceFactor) -> Result<(i32, i32), PilError> {
    match factor {
        ReduceFactor::Scalar(value) => {
            let value = reduce_c_int(value)?;
            Ok((value, value))
        }
        ReduceFactor::Sequence(values) => {
            if values.len() != 2 {
                return Err(PilError::TypeError(format!(
                    "argument 1 must be sequence of length 2, not {}",
                    values.len()
                )));
            }
            Ok((reduce_c_int(values[0])?, reduce_c_int(values[1])?))
        }
        ReduceFactor::SequenceLength { length } => Err(PilError::TypeError(format!(
            "argument 1 must be sequence of length 2, not {length}"
        ))),
        ReduceFactor::FloatingSequence(_) => Err(PilError::TypeError(
            "'float' object cannot be interpreted as an integer".into(),
        )),
        ReduceFactor::Invalid(type_name) => Err(PilError::TypeError(format!(
            "'{type_name}' object cannot be interpreted as an integer"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_reduce_factors(x_factor: i32, y_factor: i32) -> Result<(u32, u32), PilError> {
    if x_factor <= 0 || y_factor <= 0 {
        return Err(PilError::ValueError("scale must be > 0".into()));
    }
    Ok((x_factor as u32, y_factor as u32))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn parse_reduce_box_coordinates(
    box_coords: Option<ReduceBox>,
    width: i32,
    height: i32,
) -> Result<(i32, i32, i32, i32), PilError> {
    match box_coords {
        None => Ok((0, 0, width, height)),
        Some(box_coords) => {
            let (left, upper, right, lower) = parse_reduce_box_values(box_coords)?;
            Ok((
                reduce_c_int(left)?,
                reduce_c_int(upper)?,
                reduce_c_int(right)?,
                reduce_c_int(lower)?,
            ))
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn parse_reduce_box_values(box_coords: ReduceBox) -> Result<(i64, i64, i64, i64), PilError> {
    match box_coords {
        ReduceBox::Sequence(values) if values.len() == 4 => {
            Ok((values[0], values[1], values[2], values[3]))
        }
        ReduceBox::Sequence(values) => {
            return Err(PilError::TypeError(format!(
                "argument 2 must be sequence of length 4, not {}",
                values.len()
            )));
        }
        ReduceBox::SequenceLength { length } => {
            return Err(PilError::TypeError(format!(
                "argument 2 must be sequence of length 4, not {length}"
            )));
        }
        ReduceBox::Invalid => {
            return Err(PilError::TypeError("box must be a 4-item sequence".into()));
        }
        ReduceBox::InvalidType(type_name) => {
            return Err(PilError::TypeError(format!(
                "argument 2 must be 4-item sequence, not {type_name}"
            )));
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn validate_reduce_box(
    coordinates: (i32, i32, i32, i32),
    width: i32,
    height: i32,
) -> Result<(), PilError> {
    let (left, top, right, bottom) = coordinates;
    if left < 0 || top < 0 {
        return Err(PilError::ValueError("box offset can't be negative".into()));
    }
    if right > width || bottom > height {
        return Err(PilError::ValueError(
            "box can't exceed original image size".into(),
        ));
    }
    if right <= left || bottom <= top {
        return Err(PilError::ValueError("box can't be empty".into()));
    }
    Ok(())
}

/// Reduce arguments after their C-int conversions and source-size lookup.
#[derive(Clone, Copy)]
pub(crate) struct ValidatedResizeReduce {
    pub(crate) x_factor: u32,
    pub(crate) y_factor: u32,
    pub(crate) coordinates: (i32, i32, i32, i32),
    pub(crate) width: i32,
    pub(crate) height: i32,
}

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) fn validate_resize_reduce_request(
    x_scale: i32,
    y_scale: i32,
    coordinates: (i32, i32, i32, i32),
    source_size: (u32, u32),
) -> Result<ValidatedResizeReduce, PilError> {
    let width = reduce_c_int(i64::from(source_size.0))?;
    let height = reduce_c_int(i64::from(source_size.1))?;
    let (x_factor, y_factor) = validate_reduce_factors(x_scale, y_scale)?;
    validate_reduce_box(coordinates, width, height)?;
    Ok(ValidatedResizeReduce {
        x_factor,
        y_factor,
        coordinates,
        width,
        height,
    })
}

impl Image {
    /// Reduces an image using Pillow's public scalar/sequence contract.
    ///
    /// Bindings preserve sequence arity and convert integer items through their
    /// host protocol. Factor `(1, 1)` delegates to Crop, including its padded
    /// and empty-box behavior; non-identity reductions require an in-bounds box.
    /// The core owns scale positivity, mode support, and optional cropping.
    // TODO(pillow-rs#3ptb): add target-only direct-Rust parity contracts for
    // factor-one padded/empty boxes; the Python wrapper sends these to Crop.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn reduce_public(
        &self,
        factor: ReduceFactor,
        box_coords: Option<ReduceBox>,
    ) -> Result<Image, PilError> {
        let (x_scale, y_scale) = parse_reduce_factors(factor)?;
        if (x_scale, y_scale) == (1, 1) {
            // Pillow handles factor one through public Crop before Reduce's
            // mode and in-bounds checks. Keep coordinates wide through Crop's
            // ordering and extent checks instead of narrowing them here.
            return match box_coords {
                None => Ok(self.copy()),
                Some(box_coords) => {
                    let coordinates = parse_reduce_box_values(box_coords)?;
                    self.crop_signed_with_default_limit(coordinates)
                }
            };
        }
        self.reduce_core_request(x_scale, y_scale, box_coords)
    }

    /// Executes Reduce after a host wrapper has chosen whether to use its
    /// factor-one Crop shortcut.
    ///
    /// Identity sequences that reach this method follow Reduce's strict
    /// nonempty, in-bounds box contract. This keeps wrapper-specific shortcut
    /// decisions outside the pixel operation while sharing typed validation.
    #[doc(hidden)]
    // TODO(pillow-rs#3ptb): verify Python list-factor identity boxes and
    // LA/RGBA virtual conversion behavior in the frozen CPU parity matrix.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub fn reduce_core_contract(
        &self,
        factor: ReduceFactor,
        box_coords: Option<ReduceBox>,
    ) -> Result<Image, PilError> {
        let (x_scale, y_scale) = parse_reduce_factors(factor)?;
        self.reduce_core_request(x_scale, y_scale, box_coords)
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn reduce_core_request(
        &self,
        x_scale: i32,
        y_scale: i32,
        box_coords: Option<ReduceBox>,
    ) -> Result<Image, PilError> {
        let box_was_supplied = box_coords.is_some();
        let validated_factors = if box_was_supplied {
            None
        } else {
            let factors = validate_reduce_factors(x_scale, y_scale)?;
            Some(factors)
        };
        let (width, height) = self.size()?;
        let width = reduce_c_int(i64::from(width))?;
        let height = reduce_c_int(i64::from(height))?;
        let coordinates = parse_reduce_box_coordinates(box_coords, width, height)?;
        let (x_factor, y_factor) = match validated_factors {
            Some(factors) => factors,
            None => validate_reduce_factors(x_scale, y_scale)?,
        };
        validate_reduce_box(coordinates, width, height)?;

        self.reduce_validated(x_factor, y_factor, coordinates, width, height)
    }

    /// Applies Resize's fixed-arity reduction request without allocating host
    /// sequences.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn reduce_for_resize(
        &self,
        factors: (i64, i64),
        box_coords: (i64, i64, i64, i64),
    ) -> Result<Image, PilError> {
        let x_scale = reduce_c_int(factors.0)?;
        let y_scale = reduce_c_int(factors.1)?;
        let coordinates = (
            reduce_c_int(box_coords.0)?,
            reduce_c_int(box_coords.1)?,
            reduce_c_int(box_coords.2)?,
            reduce_c_int(box_coords.3)?,
        );
        let request = validate_resize_reduce_request(x_scale, y_scale, coordinates, self.size()?)?;

        self.reduce_validated(
            request.x_factor,
            request.y_factor,
            request.coordinates,
            request.width,
            request.height,
        )
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn reduce_validated(
        &self,
        x_factor: u32,
        y_factor: u32,
        coordinates: (i32, i32, i32, i32),
        width: i32,
        height: i32,
    ) -> Result<Image, PilError> {
        if let Some(mode) = self.known_mode_identity() {
            // Reject unsupported non-identity work before queuing it, so the
            // mode error is not deferred. Factor-one boxes remain crops.
            let facts = StrategyInputs {
                width: 0,
                height: 0,
                byte_len: None,
                palette: PaletteKnowledge::Unknown,
                request: RequestFacts::Unspecified,
            }
            .with_reduce_factors(x_factor, y_factor);
            let _ = OperationId::Reduce
                .support()
                .for_mode(mode)
                .assess_inputs(facts)?;
        }
        let full_box = coordinates == (0, 0, width, height);
        if x_factor == 1 && y_factor == 1 && full_box {
            return Ok(self.copy());
        }
        if x_factor == 1 && y_factor == 1 {
            // Pillow's native reducer handles factor-one requests as crops
            // before applying the mode restriction for non-identity reduces.
            return self.crop(Some(coordinates));
        }
        if full_box {
            self.reduce(x_factor, y_factor)
        } else {
            self.crop(Some(coordinates))?.reduce(x_factor, y_factor)
        }
    }

    fn transform_affine_palette_index_with_filter(
        &self,
        size: (u32, u32),
        matrix: &[f64],
        fill_index: u8,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        if !self.has_palette_mode() {
            return Err(PilError::ValueError(
                "palette fill index requires mode P".into(),
            ));
        }
        self.transform_affine_with_palette_fill(
            size,
            matrix,
            (fill_index, 0, 0, 255),
            Some(fill_index),
            filter,
            fill_is_none,
        )
    }

    fn transform_affine_with_palette_fill(
        &self,
        size: (u32, u32),
        matrix: &[f64],
        fillcolor: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        if matrix.len() != 6 {
            return Err(PilError::ValueError(
                "wrong number of matrix entries".into(),
            ));
        }
        let (dst_w, dst_h) = size;
        let data = matrix.to_vec();
        // Build a 3x3 affine matrix padded to 9 values for TransformMethod::Affine
        let fill = Some(fillcolor);
        Ok(Image::push_op(
            self,
            PipelineOp::Transform {
                w: dst_w,
                h: dst_h,
                method: TransformMethod::Affine,
                data: data.into(),
                filter,
                fill,
                fill_is_none,
                palette_fill,
            },
        ))
    }

    fn transform_perspective_with_palette_fill(
        &self,
        size: (u32, u32),
        data: &[f64],
        fillcolor: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        if data.len() != 8 {
            return Err(PilError::ValueError("wrong number of data points".into()));
        }
        Ok(Image::push_op(
            self,
            PipelineOp::Transform {
                w: size.0,
                h: size.1,
                method: TransformMethod::Perspective,
                data: data.to_vec().into(),
                filter,
                fill: Some(fillcolor),
                fill_is_none,
                palette_fill,
            },
        ))
    }

    fn transform_quad_with_palette_fill(
        &self,
        size: (u32, u32),
        data: &[f64],
        fillcolor: (u8, u8, u8, u8),
        palette_fill: Option<u8>,
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        if data.len() != 8 {
            return Err(PilError::ValueError("wrong number of data points".into()));
        }
        Ok(Image::push_op(
            self,
            PipelineOp::Transform {
                w: size.0,
                h: size.1,
                method: TransformMethod::Quad,
                data: data.to_vec().into(),
                filter,
                fill: Some(fillcolor),
                fill_is_none,
                palette_fill,
            },
        ))
    }

    /// Reduces image size by integer factors using box downsampling.
    ///
    /// # Errors
    ///
    /// Currently returns `Ok(Image)`; invalid factor handling is reported by
    /// pipeline execution.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub fn reduce(&self, x_factor: u32, y_factor: u32) -> Result<Image, PilError> {
        Ok(Image::push_op(
            self,
            PipelineOp::Reduce { x_factor, y_factor },
        ))
    }

    fn transform_mesh_with_filter(
        &self,
        size: (u32, u32),
        data: Vec<f64>,
        fillcolor: (u8, u8, u8, u8),
        filter: ResampleFilter,
        fill_is_none: bool,
    ) -> Result<Image, PilError> {
        Ok(Image::push_op(
            self,
            PipelineOp::Transform {
                w: size.0,
                h: size.1,
                method: TransformMethod::Mesh,
                data: data.into(),
                filter,
                fill: Some(fillcolor),
                fill_is_none,
                palette_fill: None,
            },
        ))
    }
}
