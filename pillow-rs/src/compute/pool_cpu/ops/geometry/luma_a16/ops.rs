//! Pad contract and architecture selection for ImageLumaA16.

use super::default::pad_impl;
use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::PadFrame;
use crate::compute::registry::support::{
    ModeSupport, OperationId, OutputModeRule, StrategySelection,
};
use crate::compute::{Architecture, registry::support::ImplementationSupport};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

// NO_PILLOW_SUPPORT: Pad preserves this internal high-depth mode and u16 samples.
// TODO(pillow-rs#3ptb): verify recorded u16 fill, opaque alpha, and AVX-512F selection outputs.
const ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::pad_strategies::avx512f_architecture(
        Mode::ImageLumaA16,
        2,
        2,
    )];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu_core_only(
    OperationId::Pad,
    Mode::ImageLumaA16,
    OutputModeRule::Preserve,
    super::super::ops::CORE_ONLY_U16_FILL_INPUTS,
    &ARCHITECTURES,
    "native high-depth Pad extends the Pillow operation contract",
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<(DynamicImage, u64, u64), PilError> {
    match super::super::helpers::pad_strategies::selected_architecture(
        selection,
        Mode::ImageLumaA16,
    )? {
        Architecture::Default => {
            pad_impl::pad(image, frame).map(|output| (DynamicImage::ImageLumaA16(output), 0, 0))
        }
        Architecture::Avx512F => super::avx512f::pad_impl::pad(image, frame, selection)
            .map(|(output, blocks, tail)| (DynamicImage::ImageLumaA16(output), blocks, tail)),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for ImageLumaA16 Pad"
        ))),
    }
}
