//! Pad contract and architecture selection for ImageRgbPremultiplied8.

use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::PadFrame;
use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategySelection,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

const ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::pad_strategies::avx512f_architecture(
        Mode::ImageRgbPremultiplied8,
        4,
        1,
    )];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Pad,
    Mode::ImageRgbPremultiplied8,
    OutputModeRule::Preserve,
    super::super::ops::MODE_ENCODED_FILL_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &RgbaImage,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<(DynamicImage, u64, u64), PilError> {
    match super::super::helpers::pad_strategies::selected_architecture(
        selection,
        Mode::ImageRgbPremultiplied8,
    )? {
        Architecture::Default => super::default::pad_impl::pad(image, frame)
            .map(|output| (DynamicImage::ImageRgbPremultiplied8(output), 0, 0)),
        Architecture::Avx512F => {
            super::avx512f::pad_impl::pad(image, frame, selection).map(|(output, blocks, tail)| {
                (DynamicImage::ImageRgbPremultiplied8(output), blocks, tail)
            })
        }
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for ImageRgbPremultiplied8 Pad"
        ))),
    }
}
