//! Pad contract and architecture selection for ImagePaletteAlpha8.

use crate::compute::pool_cpu::ops::geometry::helpers::pad_dimensions::PadFrame;
use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategySelection,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

static ARCHITECTURES: [ImplementationSupport; 4] =
    crate::compute::pool_cpu::ops::geometry::helpers::pad_strategies::byte_vector_architectures(
        Mode::ImagePaletteAlpha8,
        2,
    );

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Pad,
    Mode::ImagePaletteAlpha8,
    OutputModeRule::Preserve,
    super::super::ops::PALETTE_FILL_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &crate::raster::GrayAlphaImage,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<(DynamicImage, u64, u64), PilError> {
    let architecture = super::super::helpers::pad_strategies::selected_architecture(
        selection,
        Mode::ImagePaletteAlpha8,
    )?;
    match architecture {
        Architecture::Default => super::default::pad_impl::pad(image, frame)
            .map(|output| (DynamicImage::ImagePaletteAlpha8(output), 0, 0)),
        Architecture::Avx512F => super::avx512f::pad_impl::pad(image, frame, selection)
            .map(|(output, blocks, tail)| (DynamicImage::ImagePaletteAlpha8(output), blocks, tail)),
        Architecture::Sse2 => super::sse2::pad_impl::pad(image, frame)
            .map(|(output, blocks, tail)| (DynamicImage::ImagePaletteAlpha8(output), blocks, tail)),
        Architecture::Neon => super::neon::pad_impl::pad(image, frame)
            .map(|(output, blocks, tail)| (DynamicImage::ImagePaletteAlpha8(output), blocks, tail)),
        Architecture::WasmSimd128 => super::wasm_simd128::pad_impl::pad(image, frame)
            .map(|(output, blocks, tail)| (DynamicImage::ImagePaletteAlpha8(output), blocks, tail)),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for ImagePaletteAlpha8 Pad"
        ))),
    }
}
