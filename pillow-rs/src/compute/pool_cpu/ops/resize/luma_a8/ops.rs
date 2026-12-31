//! Exact luma_a8 mode selection for Resize.

use crate::compute::registry::support::{ImplementationSupport, ModeSupport, StrategySelection};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::pipeline::ResampleFilter;
use crate::raster::{GrayAlphaImage, Mode};

static RESIZE_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::native_byte_architectures(Mode::ImageLumaA8, 2, false);
static RESIZE_BOXED_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::boxed_byte_architectures(Mode::ImageLumaA8, 2, false);

pub(crate) const SUPPORT: ModeSupport =
    super::super::helpers::support::native_mode_support(Mode::ImageLumaA8, &RESIZE_ARCHITECTURES);
pub(crate) const BOXED_SUPPORT: ModeSupport = super::super::helpers::support::boxed_mode_support(
    Mode::ImageLumaA8,
    &RESIZE_BOXED_ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn resize(
    context: &ExecutionContext,
    selection: &StrategySelection,
    image: &GrayAlphaImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
) -> Result<GrayAlphaImage, PilError> {
    let architecture = selection.implementation.architecture;
    super::super::helpers::strategy::resize_byte_native::<_, 2>(
        context,
        selection,
        image.as_raw(),
        image.dimensions(),
        width,
        height,
        filter,
        bounds,
        || super::default::resize_impl::execute(image, width, height, filter, bounds),
        |bounds| match architecture {
            Architecture::Sse2 => match bounds {
                Some(bounds) => {
                    super::sse2::resize_impl::execute_boxed(image, width, height, bounds, filter)
                }
                None => super::sse2::resize_impl::execute(image, width, height, filter),
            },
            Architecture::Neon => match bounds {
                Some(bounds) => {
                    super::neon::resize_impl::execute_boxed(image, width, height, bounds, filter)
                }
                None => super::neon::resize_impl::execute(image, width, height, filter),
            },
            Architecture::WasmSimd128 => match bounds {
                Some(bounds) => super::wasm_simd128::resize_impl::execute_boxed(
                    image, width, height, bounds, filter,
                ),
                None => super::wasm_simd128::resize_impl::execute(image, width, height, filter),
            },
            _ => Err(PilError::InternalError(format!(
                "luma_a8 Resize received unsupported architecture {architecture:?}"
            ))),
        },
        |bytes| {
            GrayAlphaImage::from_raw(width, height, bytes).ok_or_else(|| {
                PilError::ValueError("resize_la: failed to create output buffer".into())
            })
        },
    )
}

/// Executes Resize's straight-alpha reducing-gap route for native LA samples.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn resize_with_reducing_gap(
    image: &GrayAlphaImage,
    destination: (u32, u32),
    filter: ResampleFilter,
    bounds: (f64, f64, f64, f64),
    gap: f64,
) -> Result<GrayAlphaImage, PilError> {
    let bytes = super::super::helpers::alpha_samples::resize_with_reducing_gap::<2>(
        image.as_raw(),
        image.dimensions(),
        destination,
        filter,
        bounds,
        gap,
    )?;
    GrayAlphaImage::from_raw(destination.0, destination.1, bytes)
        .ok_or_else(|| PilError::ValueError("resize_la: failed to create output buffer".into()))
}
