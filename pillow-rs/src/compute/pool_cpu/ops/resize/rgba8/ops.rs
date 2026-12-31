//! Exact rgba8 mode selection for Resize.

use crate::compute::registry::support::{ImplementationSupport, ModeSupport, StrategySelection};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::pipeline::ResampleFilter;
use crate::raster::{Mode, RgbaImage};

static RESIZE_ARCHITECTURES: [ImplementationSupport; 4] =
    super::super::helpers::support::native_byte_avx512f_architectures(Mode::ImageRgba8);
static RESIZE_BOXED_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::boxed_byte_architectures(Mode::ImageRgba8, 4, false);

pub(crate) const SUPPORT: ModeSupport =
    super::super::helpers::support::native_mode_support(Mode::ImageRgba8, &RESIZE_ARCHITECTURES);
pub(crate) const BOXED_SUPPORT: ModeSupport = super::super::helpers::support::boxed_mode_support(
    Mode::ImageRgba8,
    &RESIZE_BOXED_ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn resize(
    context: &ExecutionContext,
    selection: &StrategySelection,
    image: &RgbaImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
) -> Result<RgbaImage, PilError> {
    let architecture = selection.implementation.architecture;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if architecture == Architecture::Avx512F {
        return super::avx512f::resize_impl::execute(
            context, selection, image, width, height, filter, bounds,
        );
    }
    super::super::helpers::strategy::resize_byte_native::<_, 4>(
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
                "rgba8 Resize received unsupported architecture {architecture:?}"
            ))),
        },
        |bytes| {
            RgbaImage::from_raw(width, height, bytes).ok_or_else(|| {
                PilError::ValueError("resize_rgba: failed to create output buffer".into())
            })
        },
    )
}

/// Executes Resize's straight-alpha reducing-gap route for native RGBA samples.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn resize_with_reducing_gap(
    image: &RgbaImage,
    destination: (u32, u32),
    filter: ResampleFilter,
    bounds: (f64, f64, f64, f64),
    gap: f64,
) -> Result<RgbaImage, PilError> {
    let bytes = super::super::helpers::alpha_samples::resize_with_reducing_gap::<4>(
        image.as_raw(),
        image.dimensions(),
        destination,
        filter,
        bounds,
        gap,
    )?;
    RgbaImage::from_raw(destination.0, destination.1, bytes)
        .ok_or_else(|| PilError::ValueError("resize_rgba: failed to create output buffer".into()))
}
