//! ImageOps.expand strategy for exact ImagePalette8 storage.

#[path = "default/expand_impl.rs"]
mod default;

use crate::compute::pool_cpu::ops::imageops::helpers::expand_strategy::declare_expand_byte_mode;

declare_expand_byte_mode!(
    ImagePalette8,
    1,
    crate::compute::registry::support::ExpandFillRule::PaletteIndexOrColor,
);
