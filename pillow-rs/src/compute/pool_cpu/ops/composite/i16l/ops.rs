//! Exact-mode strategy entry for ImageI16L.

use crate::compute::registry::support::{OperationId, StrategySelection};
use crate::error::PilError;
use crate::raster::{DynamicImage, Luma16Image, Mode};
use std::sync::Arc;

pub(crate) const MODE: Mode = Mode::ImageI16L;

super::super::helpers::declare_composite_module_support!(ImageI16L, scalar);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn merge(
    source: &Luma16Image,
    remaining: &[Arc<DynamicImage>],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::super::helpers::strategy::require_default(selection, OperationId::Merge, MODE)?;
    super::default::operations::merge(source, remaining)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn composite(
    source: &DynamicImage,
    destination: &DynamicImage,
    mask: &DynamicImage,
    mask_alpha: bool,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    super::super::helpers::strategy::require_default(
        selection,
        OperationId::CompositeModule,
        MODE,
    )?;
    super::default::operations::composite(source, destination, mask, mask_alpha)
}
