//! Exact-mode strategy entry for ImageRgbPremultiplied8.

use crate::compute::registry::support::{OperationId, StrategySelection};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};
use std::sync::Arc;

pub(crate) const MODE: Mode = Mode::ImageRgbPremultiplied8;

super::super::helpers::declare_composite_module_support!(ImageRgbPremultiplied8, vector(4));

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn merge(
    source: &GrayImage,
    remaining: &[Arc<DynamicImage>],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::super::helpers::strategy::require_default(selection, OperationId::Merge, MODE)?;
    super::default::operations::merge(source, remaining)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn blend(
    source: &DynamicImage,
    other: &DynamicImage,
    alpha: f64,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::super::helpers::blend::execute_selected(source, other, MODE, 4, alpha, selection)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn composite(
    source: &DynamicImage,
    destination: &DynamicImage,
    mask: &DynamicImage,
    mask_alpha: bool,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::super::helpers::composite::execute_byte_selected(
        source,
        destination,
        mask,
        mask_alpha,
        MODE,
        4,
        selection,
        |plan| crate::compute::pool_cpu::ops::paste::rgb_premultiplied8::ops::execute(plan),
    )
}
