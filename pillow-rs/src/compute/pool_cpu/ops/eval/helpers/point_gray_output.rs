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

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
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

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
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
