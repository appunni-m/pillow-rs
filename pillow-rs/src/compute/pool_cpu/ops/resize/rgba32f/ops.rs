//! Exact typed Resize strategy for internal 32-bit float RGBA.

// NO_PILLOW_SUPPORT: this native float mode extends Pillow's Resize modes.
use crate::compute::registry::support::{ModeSupport, OperationId, StrategySelection};
use crate::raster::{DynamicImage, Mode, Rgba32FImage};

pub(crate) const SUPPORT: ModeSupport = ModeSupport::serial(
    OperationId::Resize,
    Mode::ImageRgba32F,
    super::super::helpers::support::INPUTS,
);
pub(crate) const BOXED_SUPPORT: ModeSupport = ModeSupport::serial(
    OperationId::ResizeBoxed,
    Mode::ImageRgba32F,
    super::super::helpers::support::INPUTS,
);

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn resize_selected(
    context: &crate::compute::ExecutionContext,
    selection: &StrategySelection,
    input: &Rgba32FImage,
    width: u32,
    height: u32,
    filter: crate::pipeline::ResampleFilter,
    bounds: super::super::helpers::typed_nearest::BoxBounds,
) -> Result<DynamicImage, crate::error::PilError> {
    super::super::helpers::strategy::require_default_architecture(context, selection)?;
    Ok(DynamicImage::ImageRgba32F(
        super::default::resize_impl::execute(input, width, height, filter, bounds)?,
    ))
}
