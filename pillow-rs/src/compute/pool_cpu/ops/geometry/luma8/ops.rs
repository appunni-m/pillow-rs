//! Pad contract and architecture selection for ImageLuma8.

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
        Mode::ImageLuma8,
        1,
    );

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Pad,
    Mode::ImageLuma8,
    OutputModeRule::Preserve,
    super::super::ops::MODE_ENCODED_FILL_INPUTS,
    &ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad(
    image: &crate::raster::GrayImage,
    frame: PadFrame,
    selection: &StrategySelection,
) -> Result<(DynamicImage, u64, u64), PilError> {
    let architecture =
        super::super::helpers::pad_strategies::selected_architecture(selection, Mode::ImageLuma8)?;
    match architecture {
        Architecture::Default => super::default::pad_impl::pad(image, frame)
            .map(|output| (DynamicImage::ImageLuma8(output), 0, 0)),
        Architecture::Avx512F => super::avx512f::pad_impl::pad(image, frame, selection)
            .map(|(output, blocks, tail)| (DynamicImage::ImageLuma8(output), blocks, tail)),
        Architecture::Sse2 => super::sse2::pad_impl::pad(image, frame)
            .map(|(output, blocks, tail)| (DynamicImage::ImageLuma8(output), blocks, tail)),
        Architecture::Neon => super::neon::pad_impl::pad(image, frame)
            .map(|(output, blocks, tail)| (DynamicImage::ImageLuma8(output), blocks, tail)),
        Architecture::WasmSimd128 => super::wasm_simd128::pad_impl::pad(image, frame)
            .map(|(output, blocks, tail)| (DynamicImage::ImageLuma8(output), blocks, tail)),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for ImageLuma8 Pad"
        ))),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn try_vertical_append(
    image: &crate::raster::GrayImage,
    frame: PadFrame,
    selection: &StrategySelection,
    content_source: super::super::ops::PadContentSource,
) -> Result<Option<(DynamicImage, u64, u64)>, PilError> {
    use super::super::ops::PadContentSource::{Input, Resized};

    let architecture =
        super::super::helpers::pad_strategies::selected_architecture(selection, Mode::ImageLuma8)?;
    match (content_source, architecture) {
        (Input | Resized, Architecture::Default) => {
            super::super::helpers::pad_samples::pad_vertical_append(
                image,
                frame,
                super::default::pad_impl::fill(frame.color),
            )
            .map(|output| output.map(|output| (DynamicImage::ImageLuma8(output), 0, 0)))
        }
        (Input, Architecture::Sse2 | Architecture::Neon | Architecture::WasmSimd128) => {
            super::super::helpers::pad_native_vector::pad_vertical_append::<_, false>(
                image,
                frame,
                super::default::pad_impl::fill(frame.color),
            )
            .map(|output| {
                output
                    .map(|(output, blocks, tail)| (DynamicImage::ImageLuma8(output), blocks, tail))
            })
        }
        _ => Ok(None),
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn try_direct_resize_into_canvas(
    image: &crate::raster::GrayImage,
    frame: PadFrame,
    resize: Option<&crate::compute::pool_cpu::ops::resize::ops::PreparedResize<'_>>,
    selection: &StrategySelection,
) -> Result<Option<DynamicImage>, PilError> {
    let Some(resize) = resize else {
        return Ok(None);
    };
    let architecture =
        super::super::helpers::pad_strategies::selected_architecture(selection, Mode::ImageLuma8)?;
    if resize.selection().implementation.architecture != architecture {
        return Ok(None);
    }
    super::helpers::resize_window::resize_into_canvas(image, frame, resize)
        .map(|padded| padded.map(DynamicImage::ImageLuma8))
}
