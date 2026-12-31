//! Exact one-byte-per-pixel mode dispatch for Resize.

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{ImplementationSupport, ModeSupport, StrategySelection};
use crate::error::PilError;
use crate::pipeline::ResampleFilter;
use crate::raster::{GrayImage, Mode};

static RESIZE_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::native_byte_architectures(Mode::One, 1, true);
static RESIZE_BOXED_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::boxed_byte_architectures(Mode::One, 1, true);

pub(crate) const SUPPORT: ModeSupport =
    super::super::helpers::support::native_mode_support(Mode::One, &RESIZE_ARCHITECTURES);
pub(crate) const BOXED_SUPPORT: ModeSupport =
    super::super::helpers::support::boxed_mode_support(Mode::One, &RESIZE_BOXED_ARCHITECTURES);

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) const fn effective_filter(_requested: ResampleFilter) -> ResampleFilter {
    ResampleFilter::Nearest
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) fn resize(
    context: &ExecutionContext,
    selection: &StrategySelection,
    image: &GrayImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
) -> Result<GrayImage, PilError> {
    super::super::helpers::strategy::resize_byte_nearest::<_, 1>(
        context,
        selection,
        image.as_raw(),
        image.dimensions(),
        width,
        height,
        filter,
        bounds,
        || super::default::resize_impl::execute(image, width, height, filter, bounds),
        |bytes| super::default::resize_impl::from_nearest_bytes(bytes, width, height),
    )
}
