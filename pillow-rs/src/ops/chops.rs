//! Pillow `ImageChops`-style channel operations.
//!
//! Functions return lazy pipeline images that combine one or two inputs.
//! Binary arithmetic clips to the overlapping dimensions after validating modes.

use std::sync::Arc;

use crate::compute::registry::support::OperationId;
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::Mode;

/// Retains a secondary input for a deferred Chops operation.
// TODO(pillow-rs#3ptb): stable `Arc::try_new` is unavailable, so lazy Chops
// constructors cannot report this control-block allocation as MemoryError.
// VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
#[inline]
fn retained_operand(image: &Image) -> Arc<Image> {
    Arc::new(image.clone())
}

// TODO(pillow-rs#3ptb): freeze direct Rust Chops mode-resolution and decoder
// fault ordering at construction and first materialization. Python ImageChops
// wrappers load both operands in Pillow order before calling these lazy
// constructors.
// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
/// Validate the native byte-layout compatibility enforced by
/// `ImagingChops` before it allocates a result image. Modes in the same byte
/// width family are intentionally compatible (for example `P` with `L` and
/// `YCbCr` with `RGB`); scalar `I`/`F` and 16-bit modes are rejected by the
/// operation's declared support contract.
fn validate_binary_operands(
    operation: OperationId,
    image1: &Image,
    image2: &Image,
) -> Result<(), PilError> {
    let mode1 = image1.mode_identity()?;
    // Chops.c clips binary results to the smaller width and height; unequal
    // dimensions are valid. Backend admission still checks its own layout needs.
    validate_binary_mode_pair(operation, mode1, image2)
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn validate_binary_mode_pair(
    operation: OperationId,
    mode1: Mode,
    image2: &Image,
) -> Result<(), PilError> {
    let mode_support = operation.support().for_mode(mode1);
    mode_support.validate_chops_secondary_mode(|| image2.mode_identity())
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn validate_logical_operands(
    operation: OperationId,
    image1: &Image,
    image2: &Image,
) -> Result<(), PilError> {
    let mode_support = operation.support().for_mode(image1.mode_identity()?);
    mode_support.validate_chops_secondary_mode(|| image2.mode_identity())?;
    // Pillow's mode-1 logical Chops clips each axis to the overlap, including
    // an empty overlap. Mode compatibility does not require equal dimensions.
    Ok(())
}

/// Adds two images with scale and offset.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn add(image1: &Image, image2: &Image, scale: f64, offset: f64) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsAdd, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Add {
            other: retained_operand(image2),
            scale,
            offset,
        },
    ))
}

/// Subtracts `image2` from `image1` with scale and offset.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn subtract(
    image1: &Image,
    image2: &Image,
    scale: f64,
    offset: f64,
) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsSubtract, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Subtract {
            other: retained_operand(image2),
            scale,
            offset,
        },
    ))
}

/// Multiplies two images channel-by-channel.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn multiply(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsMultiply, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Multiply {
            other: retained_operand(image2),
        },
    ))
}

/// Applies screen blend mode.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn screen(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsScreen, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Screen {
            other: retained_operand(image2),
        },
    ))
}

/// Keeps the darker pixel at each position.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn darker(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsDarker, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Darker {
            other: retained_operand(image2),
        },
    ))
}

/// Keeps the lighter pixel at each position.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn lighter(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsLighter, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Lighter {
            other: retained_operand(image2),
        },
    ))
}

/// Computes absolute channel difference between two images.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn difference(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsDifference, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Difference {
            other: retained_operand(image2),
        },
    ))
}

/// Applies overlay blend mode.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn overlay(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsOverlay, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::Overlay {
            other: retained_operand(image2),
        },
    ))
}

/// Applies soft-light blend mode.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn soft_light(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsSoftLight, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::SoftLight {
            other: retained_operand(image2),
        },
    ))
}

/// Applies hard-light blend mode.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn hard_light(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsHardLight, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::HardLight {
            other: retained_operand(image2),
        },
    ))
}

/// Applies logical AND, writing 255 when both stored samples are nonzero.
///
/// # Errors
///
/// Returns an error if either input is not mode `1` or its mode cannot be read.
/// Unequal dimensions clip to the overlap; execution errors are deferred.
pub fn logical_and(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_logical_operands(OperationId::ChopsLogicalAnd, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::LogicalAnd {
            other: retained_operand(image2),
        },
    ))
}

/// Applies logical OR, writing 255 when either stored sample is nonzero.
///
/// # Errors
///
/// Returns an error if either input is not mode `1` or its mode cannot be read.
/// Unequal dimensions clip to the overlap; execution errors are deferred.
pub fn logical_or(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_logical_operands(OperationId::ChopsLogicalOr, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::LogicalOr {
            other: retained_operand(image2),
        },
    ))
}

/// Applies logical XOR, writing 255 when exactly one stored sample is nonzero.
///
/// # Errors
///
/// Returns an error if either input is not mode `1` or its mode cannot be read.
/// Unequal dimensions clip to the overlap; execution errors are deferred.
pub fn logical_xor(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_logical_operands(OperationId::ChopsLogicalXor, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::LogicalXor {
            other: retained_operand(image2),
        },
    ))
}

/// Duplicate an image through the compute pipeline.
///
/// The typed pipeline entry preserves the exact raster mode and wrapper
/// metadata. `ChopsDuplicate` currently uses its fallible mode-owned Default
/// clone and records the selected fallback for non-Default CPU requests.
// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub fn duplicate(image: &Image) -> Image {
    Image::push_op(image, PipelineOp::Duplicate)
}

/// Inverts an image through the ImageChops compatibility surface.
///
/// # Errors
///
/// Returns [`PilError`] while determining the image mode or materializing
/// the pipeline result.
pub fn invert(image: &Image) -> Result<Image, PilError> {
    Ok(Image::push_op(image, PipelineOp::InvertChops))
}

/// Offsets image contents by wrapping pixels around both axes.
///
/// # Errors
///
/// Currently returns `Ok(Image)`; deferred pipeline execution reports later
/// materialization failures.
pub fn offset(image: &Image, xoffset: i32, yoffset: i32) -> Result<Image, PilError> {
    Ok(Image::push_op(
        image,
        PipelineOp::Offset {
            x: xoffset,
            y: yoffset,
        },
    ))
}

/// Offsets image contents, using `xoffset` for the omitted y offset.
pub fn offset_with_default(
    image: &Image,
    xoffset: i32,
    yoffset: Option<i32>,
) -> Result<Image, PilError> {
    offset(image, xoffset, yoffset.unwrap_or(xoffset))
}

/// Adds two images modulo 256.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn add_modulo(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsAddModulo, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::AddModulo {
            other: retained_operand(image2),
        },
    ))
}

/// Subtracts two images modulo 256.
///
/// # Errors
///
/// Returns an error for unsupported or incompatible byte-mode layouts. The
/// result clips to the smaller width and height; execution errors are deferred.
pub fn subtract_modulo(image1: &Image, image2: &Image) -> Result<Image, PilError> {
    validate_binary_operands(OperationId::ChopsSubtractModulo, image1, image2)?;
    Ok(Image::push_op(
        image1,
        PipelineOp::SubtractModulo {
            other: retained_operand(image2),
        },
    ))
}

/// Fills active channels with a constant byte value.
///
/// # Errors
///
/// Currently returns `Ok(Image)`; deferred pipeline execution reports later
/// materialization failures.
pub fn constant(image: &Image, value: u8) -> Result<Image, PilError> {
    Ok(Image::push_op(image, PipelineOp::Constant { value }))
}
