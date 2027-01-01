//! Point output strategies for single-byte source modes.

use super::{lut, strategy};
use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OutputModeRule, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, GrayImage, Mode, RgbImage, RgbaImage};

const NATIVE_INPUT: InputContract = InputContract::ExactNativeBytes {
    channels: 1,
    overflow_reason: "Point source dimensions overflowed",
    mismatch_reason: "Point source bytes did not match dimensions",
};
const INPUTS: &[InputContract] = &[InputContract::PointModeOutputLutEntries, NATIVE_INPUT];

// VERIFY: source=reviewed@2027-01-01/point-i32; parity=pending; benchmark=pending
pub(crate) const fn support(source: Mode, target: Mode) -> Option<ModeSupport> {
    match (source, target) {
        (Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8, target)
            if matches!(
                target,
                Mode::One
                    | Mode::ImageLuma8
                    | Mode::ImagePalette8
                    | Mode::ImageLumaA8
                    | Mode::ImageLaPremultiplied8
                    | Mode::ImagePaletteAlpha8
                    | Mode::ImageRgb8
                    | Mode::ImageYCbCr8
                    | Mode::ImageLab8
                    | Mode::ImageHsv8
                    | Mode::ImageRgba8
                    | Mode::ImageRgbPremultiplied8
                    | Mode::ImageRgbx8
                    | Mode::ImageCmyk8
                    | Mode::ImageI32
            ) =>
        {
            ()
        }
        _ => return None,
    }
    Some(ModeSupport::cpu(
        OperationId::PointModeOutput,
        source,
        OutputModeRule::Fixed(target),
        INPUTS,
        &[],
    ))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
pub(crate) fn execute_i32(
    input: &GrayImage,
    lut: &[i32],
    source: Mode,
    ctx: &ExecutionContext,
) -> Result<(DynamicImage, StrategySelection), PilError> {
    let support = support(source, Mode::ImageI32).ok_or_else(|| {
        PilError::ValueError("point operation not supported for this mode".into())
    })?;
    if lut.len() != 256 {
        return Err(PilError::ValueError("wrong number of lut entries".into()));
    }
    let facts =
        strategy::point_float_facts(input.width(), input.height(), input.as_raw().len(), 256)
            .with_point_mode_output_lut(source, Mode::ImageI32, 256);
    let selection = strategy::select(support, facts, ctx)?;
    let length = input
        .as_raw()
        .len()
        .checked_mul(4)
        .ok_or_else(|| PilError::InternalError("Point I output size overflowed".into()))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for &sample in input.as_raw() {
        bytes.extend_from_slice(&lut[usize::from(sample)].to_le_bytes());
    }
    let output = RgbaImage::from_raw(input.width(), input.height(), bytes)
        .ok_or_else(|| PilError::InternalError("invalid Point I dimensions".into()))?;
    Ok((DynamicImage::ImageI32(output), selection))
}

// VERIFY: source=reviewed@2027-01-01/point-i32; parity=pending; benchmark=pending
pub(crate) fn execute(
    input: &GrayImage,
    support: ModeSupport,
    target: Mode,
    lut: &[u8],
    ctx: &ExecutionContext,
) -> Result<(DynamicImage, StrategySelection), PilError> {
    let source = match support {
        ModeSupport::Supported { default, .. } => default.id.mode,
        ModeSupport::Rejected { .. } => {
            return Err(PilError::InternalError(
                "rejected Point gray strategy".into(),
            ));
        }
    };
    let facts = strategy::facts(
        input.width(),
        input.height(),
        input.as_raw().len(),
        lut.len(),
    )
    .with_point_mode_output_lut(source, target, lut.len());
    let selection = strategy::select(support, facts, ctx)?;
    let output = match target {
        Mode::ImageLuma8 | Mode::ImagePalette8 => {
            let bytes = lut::map_native_byte_lut::<1>(input.as_raw(), lut)?
                .ok_or_else(|| PilError::InternalError("invalid Point gray LUT".into()))?;
            let image = GrayImage::from_raw(input.width(), input.height(), bytes)
                .ok_or_else(|| PilError::InternalError("invalid Point gray dimensions".into()))?;
            if target == Mode::ImageLuma8 {
                DynamicImage::ImageLuma8(image)
            } else {
                DynamicImage::ImagePalette8(image)
            }
        }
        Mode::ImageRgb8 => DynamicImage::ImageRgb8(super::point_rgb::execute(input, lut)?),
        Mode::One => {
            let bytes = lut::map_native_byte_lut::<1>(input.as_raw(), lut)?
                .ok_or_else(|| PilError::InternalError("invalid Point gray LUT".into()))?;
            DynamicImage::One(
                GrayImage::from_raw(input.width(), input.height(), bytes).ok_or_else(|| {
                    PilError::InternalError("invalid Point gray dimensions".into())
                })?,
            )
        }
        Mode::ImageI32 => {
            return Err(PilError::ValueError(
                "signed Point requires an i32 LUT".into(),
            ));
        }
        _ => execute_multiband(input, target, lut)?,
    };
    Ok((output, selection))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
fn execute_multiband(
    input: &GrayImage,
    target: Mode,
    lut: &[u8],
) -> Result<DynamicImage, PilError> {
    let bands = target.pillow_band_count();
    let length = input
        .as_raw()
        .len()
        .checked_mul(bands)
        .ok_or_else(|| PilError::InternalError("Point output size overflowed".into()))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for &sample in input.as_raw() {
        for channel in 0..bands {
            // Pillow packs the output tables into four-byte entries. LA
            // leaves the physical alpha lane uninitialized.
            let lane = if bands == 2 && channel == 1 {
                3
            } else {
                channel
            };
            let index = usize::from(sample) * 4 + lane;
            let value = if lane < bands && index / 4 + lane * 256 < lut.len() {
                lut[index / 4 + lane * 256]
            } else {
                0
            };
            bytes.push(value);
        }
    }
    let output = match bands {
        2 => GrayAlphaImage::from_raw(input.width(), input.height(), bytes)
            .map(DynamicImage::ImageLumaA8),
        3 => RgbImage::from_raw(input.width(), input.height(), bytes).map(DynamicImage::ImageRgb8),
        4 => {
            RgbaImage::from_raw(input.width(), input.height(), bytes).map(DynamicImage::ImageRgba8)
        }
        _ => None,
    }
    .ok_or_else(|| PilError::InternalError("invalid Point output dimensions".into()))?;
    output
        .with_mode(target)
        .map_err(|_| PilError::InternalError("invalid Point output mode".into()))
}
