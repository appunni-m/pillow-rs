//! ImageRgb8 support and serial Default selection for ConvertLab.

pub(crate) use super::convert::SUPPORT as CONVERT_SUPPORT;
use crate::compute::{
    Architecture,
    registry::support::{
        InputContract, ModeSupport, OperationId, OutputModeRule, StrategySelection,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbImage};

const INPUTS: &[InputContract] = super::super::ops::RGB_INPUTS;

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::ConvertLab,
    Mode::ImageRgb8,
    OutputModeRule::Fixed(Mode::ImageLab8),
    INPUTS,
    &[],
);

pub(crate) const CONVERT_TRANSPARENT_SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::ConvertTransparent,
    Mode::ImageRgb8,
    OutputModeRule::ByTargetMode,
    super::super::ops::TRANSPARENT_RGB_INPUTS,
    &[],
);

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &RgbImage,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => super::default::convert_lab_impl::execute(source),
        _ => Err(PilError::InternalError(
            "ConvertLab selected an undeclared RGB architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-08; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute_transparent(
    source: &RgbImage,
    target: Mode,
    key: [u8; 3],
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_transparent_impl::execute(source, target, key)
        }
        _ => Err(PilError::InternalError(
            "ConvertTransparent selected an undeclared RGB architecture".into(),
        )),
    }
}
