//! Pillow-compatible image filter operations.
//!
//! Built-in filter names use Pillow `ImageFilter` kernel definitions. The
//! public methods return lazy pipeline images where possible.

use crate::checked_dims::try_vec_with_capacity;
use crate::compute::registry::support::OperationId;
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::Mode;

/// Normalizes the arguments accepted by `ImageFilter.Kernel`.
///
/// The Python facade only converts host values to Rust primitives. Keeping
/// the default kernel, scale derivation, size validation, and offset
/// conversion here means every binding observes the same convolution
/// contract.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
pub fn prepare_kernel(
    kernel: Option<Vec<f64>>,
    scale: Option<f64>,
    offset: f64,
    size: (u32, u32),
) -> Result<(Vec<f64>, f64, f32, u32), PilError> {
    let coefficient_count =
        expected_kernel_coefficient_count((i128::from(size.0), i128::from(size.1)))?;
    let (kernel, scale, offset) =
        normalize_kernel_coefficients(kernel, scale, offset, coefficient_count)?;
    let kernel_size = validate_kernel_size(size)?;
    Ok((kernel, scale, offset, kernel_size))
}

/// Converts the host-neutral kernel values before Pillow's image-mode and
/// kernel-shape checks run.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn normalize_kernel_coefficients(
    kernel: Option<Vec<f64>>,
    scale: Option<f64>,
    offset: f64,
    coefficient_count: usize,
) -> Result<(Vec<f64>, f64, f32), PilError> {
    let kernel = match kernel {
        Some(kernel) => kernel,
        None => {
            let mut kernel = try_vec_with_capacity(coefficient_count)?;
            kernel.resize(coefficient_count, 1.0);
            kernel
        }
    };
    validate_kernel_coefficient_count(Some(&kernel), coefficient_count)?;
    let scale = scale.unwrap_or_else(|| kernel.iter().sum());
    // `_imaging.filter` parses both scale and offset with the C `float`
    // format. Preserve that narrowing (including fractions and IEEE values)
    // until the CPU convolution, rather than truncating offset to an integer.
    Ok((kernel, scale, offset as f32))
}

/// Validates the kernel shape after Pillow's too-small-image copy check.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn validate_kernel_size(size: (u32, u32)) -> Result<u32, PilError> {
    let (size_x, size_y) = size;
    if size_x != size_y || (size_x != 3 && size_x != 5) {
        return Err(PilError::ValueError("bad kernel size".into()));
    }
    Ok(size_x)
}

/// Validates the coefficient count before mode and shape checks, matching
/// Pillow's generic ImagingCore filter argument parsing order.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub fn validate_kernel_coefficients(
    kernel: Option<&[f64]>,
    size: (u32, u32),
) -> Result<(), PilError> {
    let expected = expected_kernel_coefficient_count((i128::from(size.0), i128::from(size.1)))?;
    validate_kernel_coefficient_count(kernel, expected)
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn validate_kernel_coefficient_count(
    kernel: Option<&[f64]>,
    expected: usize,
) -> Result<(), PilError> {
    if kernel.is_some_and(|values| values.len() != expected) {
        return Err(PilError::ValueError("bad kernel size".into()));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn expected_kernel_coefficient_count(size: (i128, i128)) -> Result<usize, PilError> {
    let Some(count) = size.0.checked_mul(size.1) else {
        return Err(PilError::ValueError("bad kernel size".into()));
    };
    usize::try_from(count).map_err(|_| PilError::ValueError("bad kernel size".into()))
}

/// Pre-defined filter kernels matching PIL's ImageFilter module exactly.
struct FilterKernel {
    kernel: [f32; 9],
    scale: f32,
    offset: f32,
}

fn operation_for_filter_name(filter_name: &str) -> Option<OperationId> {
    match filter_name {
        "Mode" => Some(OperationId::ModeFilter),
        "UnsharpMask" => Some(OperationId::UnsharpMask),
        "GaussianBlur" => Some(OperationId::GaussianBlur),
        "BoxBlur" => Some(OperationId::BoxBlur),
        "MaxFilter" => Some(OperationId::MaxFilter),
        "MinFilter" => Some(OperationId::MinFilter),
        "MedianFilter" => Some(OperationId::MedianFilter),
        "RankFilter" => Some(OperationId::RankFilter),
        "Kernel" => Some(OperationId::Filter3x3),
        "BLUR" | "SMOOTH_MORE" => Some(OperationId::Filter5x5),
        "CONTOUR" | "DETAIL" | "EDGE_ENHANCE" | "EDGE_ENHANCE_MORE" | "EMBOSS" | "FIND_EDGES"
        | "SHARPEN" | "SMOOTH" => Some(OperationId::Filter3x3),
        _ => None,
    }
}

fn validate_filter_mode_contract(operation: OperationId, mode: Mode) -> Result<(), PilError> {
    operation.support().for_mode(mode).validate_mode()
}

impl FilterKernel {
    const fn new(kernel: [f32; 9], scale: f32, offset: f32) -> Self {
        FilterKernel {
            kernel,
            scale,
            offset,
        }
    }
}

/// PIL filter definitions (verified against Pillow 12.2.0 filterargs).
/// BLUR: 5x5 circular blur
const BLUR_5X5: [f32; 25] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];
const BLUR_5X5_SCALE: f32 = 16.0;

/// SMOOTH_MORE: 5x5 Gaussian-like (PIL 12.2.0 runtime filterargs)
const SMOOTH_MORE_5X5: [f32; 25] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 5.0, 5.0, 5.0, 1.0, 1.0, 5.0, 44.0, 5.0, 1.0, 1.0, 5.0, 5.0, 5.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];
const SMOOTH_MORE_5X5_SCALE: f32 = 100.0;

const CONTOUR: FilterKernel = FilterKernel::new(
    [-1.0, -1.0, -1.0, -1.0, 8.0, -1.0, -1.0, -1.0, -1.0],
    1.0,
    255.0,
);

const DETAIL: FilterKernel =
    FilterKernel::new([0.0, -1.0, 0.0, -1.0, 10.0, -1.0, 0.0, -1.0, 0.0], 6.0, 0.0);

const EDGE_ENHANCE: FilterKernel = FilterKernel::new(
    [-1.0, -1.0, -1.0, -1.0, 10.0, -1.0, -1.0, -1.0, -1.0],
    2.0,
    0.0,
);

const EDGE_ENHANCE_MORE: FilterKernel = FilterKernel::new(
    [-1.0, -1.0, -1.0, -1.0, 9.0, -1.0, -1.0, -1.0, -1.0],
    1.0,
    0.0,
);

// PIL 12.2.0 filterargs at runtime: ((-1, 0, 0), (0, 1, 0), (0, 0, 0))
const EMBOSS: FilterKernel =
    FilterKernel::new([-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0], 1.0, 128.0);

const FIND_EDGES: FilterKernel = FilterKernel::new(
    [-1.0, -1.0, -1.0, -1.0, 8.0, -1.0, -1.0, -1.0, -1.0],
    1.0,
    0.0,
);

const SHARPEN: FilterKernel = FilterKernel::new(
    [-2.0, -2.0, -2.0, -2.0, 32.0, -2.0, -2.0, -2.0, -2.0],
    16.0,
    0.0,
);

const SMOOTH: FilterKernel =
    FilterKernel::new([1.0, 1.0, 1.0, 1.0, 5.0, 1.0, 1.0, 1.0, 1.0], 13.0, 0.0);

impl Image {
    /// Validates whether a Python-facing filter may run for this image mode.
    // VERIFY: source=reviewed@2027-01-01/palette-blur-contract; parity=pending; benchmark=pending
    pub fn validate_filter(&self, filter_name: &str) -> Result<(), PilError> {
        let mode = self.mode_identity()?;
        // Keep early rejection on the existing palette, F32, and eager filter
        // routes. Other mode errors remain deferred to prepared execution.
        let mode_preflight = matches!(filter_name, "Mode" | "UnsharpMask")
            || mode == Mode::ImagePalette8
            || (mode == Mode::ImagePaletteAlpha8
                && matches!(filter_name, "GaussianBlur" | "BoxBlur"))
            || mode == Mode::ImageF32;
        if !mode_preflight {
            return Ok(());
        }
        if let Some(operation) = operation_for_filter_name(filter_name) {
            return validate_filter_mode_contract(operation, mode);
        }
        if mode == Mode::ImagePalette8 {
            return Err(PilError::ValueError("cannot filter palette images".into()));
        }
        if mode == Mode::ImageF32 {
            return Err(PilError::ValueError("image has wrong mode".into()));
        }
        Ok(())
    }

    /// Applies a named built-in Pillow filter.
    ///
    /// Supported names are the built-in `ImageFilter` kernels such as `"BLUR"`,
    /// `"CONTOUR"`, `"DETAIL"`, `"EDGE_ENHANCE"`, `"FIND_EDGES"`, `"SHARPEN"`,
    /// `"SMOOTH"`, and `"SMOOTH_MORE"`. Modes `"1"`, `"I"`, and `"F"` follow
    /// Pillow's mode-specific conversion rules.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] for an unknown filter name, or another
    /// [`PilError`] when mode conversion or materialization fails.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    pub fn filter(&self, filter_type: &str) -> Result<Image, PilError> {
        self.validate_filter(filter_type)?;
        self.filter_push(filter_type)
    }

    /// Push the appropriate PipelineOp for a built-in filter, without mode conversion.
    fn filter_push(&self, filter_type: &str) -> Result<Image, PilError> {
        match filter_type {
            "BLUR" => Ok(Image::push_op(
                self,
                PipelineOp::Filter5x5 {
                    kernel: BLUR_5X5,
                    scale: BLUR_5X5_SCALE,
                    offset: 0.0,
                },
            )),
            "SMOOTH_MORE" => Ok(Image::push_op(
                self,
                PipelineOp::Filter5x5 {
                    kernel: SMOOTH_MORE_5X5,
                    scale: SMOOTH_MORE_5X5_SCALE,
                    offset: 0.0,
                },
            )),
            name => {
                let k = match name {
                    "CONTOUR" => &CONTOUR,
                    "DETAIL" => &DETAIL,
                    "EDGE_ENHANCE" => &EDGE_ENHANCE,
                    "EDGE_ENHANCE_MORE" => &EDGE_ENHANCE_MORE,
                    "EMBOSS" => &EMBOSS,
                    "FIND_EDGES" => &FIND_EDGES,
                    "SHARPEN" => &SHARPEN,
                    "SMOOTH" => &SMOOTH,
                    _ => {
                        return Err(PilError::NotImplementedError(format!(
                            "Filter '{}' not yet implemented",
                            name
                        )));
                    }
                };
                Ok(Image::push_op(
                    self,
                    PipelineOp::Filter3x3 {
                        kernel: k.kernel,
                        scale: k.scale,
                        offset: k.offset,
                    },
                ))
            }
        }
    }

    /// Applies a custom convolution kernel.
    ///
    /// `size` must be square and either `3` or `5` for images large enough to
    /// apply the kernel. `kernel` must contain exactly `size * size` values.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when the image is large enough to
    /// apply an unsupported kernel shape, or the coefficient count is wrong.
    // VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
    pub fn kernel_filter(
        &self,
        kernel: Option<Vec<f64>>,
        scale: Option<f64>,
        offset: f64,
        size: (u32, u32),
    ) -> Result<Image, PilError> {
        self.kernel_filter_with_dimensions(
            kernel,
            scale,
            offset,
            (i128::from(size.0), i128::from(size.1)),
        )
    }

    /// Applies a custom kernel using the signed dimensions parsed by Pillow's
    /// ImagingCore adapter.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
    pub fn kernel_filter_with_pillow_size(
        &self,
        kernel: Vec<f64>,
        scale: f64,
        offset: f64,
        size: (i32, i32),
    ) -> Result<Image, PilError> {
        self.kernel_filter_with_dimensions(
            Some(kernel),
            Some(scale),
            offset,
            (i128::from(size.0), i128::from(size.1)),
        )
    }

    // VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
    fn kernel_filter_with_dimensions(
        &self,
        kernel: Option<Vec<f64>>,
        scale: Option<f64>,
        offset: f64,
        size: (i128, i128),
    ) -> Result<Image, PilError> {
        let coefficient_count = expected_kernel_coefficient_count(size)?;
        let (kernel, scale, offset) =
            normalize_kernel_coefficients(kernel, scale, offset, coefficient_count)?;
        self.validate_filter("Kernel")?;
        if size.0 < 0 || size.1 < 0 {
            return Err(PilError::ValueError("bad kernel size".into()));
        }
        let size = (
            u32::try_from(size.0).map_err(|_| PilError::ValueError("bad kernel size".into()))?,
            u32::try_from(size.1).map_err(|_| PilError::ValueError("bad kernel size".into()))?,
        );
        let (width, height) = self.size()?;
        if width < size.0 || height < size.1 {
            return Ok(self.copy());
        }
        let size = validate_kernel_size(size)?;
        // Pillow passes the raw `float` divisor to the C filter. In
        // particular, zero, negative, and non-finite scales are not replaced
        // with a positive sentinel; retaining them lets the CPU path follow
        // the oracle's IEEE-754 arithmetic and clip behavior.
        let scale = scale as f32;

        if size == 3 {
            let mut prepared = [0.0f32; 9];
            for (destination, source) in prepared.iter_mut().zip(kernel.iter()) {
                *destination = *source as f32;
            }
            Ok(Image::push_op(
                self,
                PipelineOp::Filter3x3 {
                    kernel: prepared,
                    scale,
                    offset,
                },
            ))
        } else {
            // `prepare_kernel` accepts only square 3x3 and 5x5 kernels, so
            // this branch is the validated 5x5 path.
            let mut prepared = [0.0f32; 25];
            for (destination, source) in prepared.iter_mut().zip(kernel.iter()) {
                *destination = *source as f32;
            }
            Ok(Image::push_op(
                self,
                PipelineOp::Filter5x5 {
                    kernel: prepared,
                    scale,
                    offset,
                },
            ))
        }
    }
}
