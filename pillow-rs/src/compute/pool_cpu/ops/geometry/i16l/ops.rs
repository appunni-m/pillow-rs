//! Pad contract and architecture selection for ImageI16L.

use super::default::pad_impl;
use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::PadFrame;
use crate::compute::registry::support::{
    ModeSupport, OperationId, OutputModeRule, StrategySelection,
};
use crate::compute::{Architecture, registry::support::ImplementationSupport};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

const ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::pad_strategies::avx512f_architecture(
        Mode::ImageI16L,
        1,
        2,
    )];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Pad,
    Mode::ImageI16L,
    OutputModeRule::Preserve,
    super::super::ops::NATIVE_U16_FILL_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &crate::raster::ImageBuffer<crate::raster::Luma<u16>, Vec<u16>>,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<(DynamicImage, u64, u64), PilError> {
    match super::super::helpers::pad_strategies::selected_architecture(selection, Mode::ImageI16L)?
    {
        Architecture::Default => {
            pad_impl::pad(image, frame).map(|output| (DynamicImage::ImageI16L(output), 0, 0))
        }
        Architecture::Avx512F => super::avx512f::pad_impl::pad(image, frame, selection)
            .map(|(output, blocks, tail)| (DynamicImage::ImageI16L(output), blocks, tail)),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for ImageI16L Pad"
        ))),
    }
}
