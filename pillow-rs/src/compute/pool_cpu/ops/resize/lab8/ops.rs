//! Exact lab8 mode selection for Resize.

use crate::compute::registry::support::{ImplementationSupport, ModeSupport, StrategySelection};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::pipeline::ResampleFilter;
use crate::raster::{Mode, RgbImage};

static RESIZE_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::native_byte_architectures(Mode::ImageLab8, 3, false);
static RESIZE_BOXED_ARCHITECTURES: [ImplementationSupport; 3] =
    super::super::helpers::support::boxed_byte_architectures(Mode::ImageLab8, 3, false);

pub(crate) const SUPPORT: ModeSupport =
    super::super::helpers::support::native_mode_support(Mode::ImageLab8, &RESIZE_ARCHITECTURES);
pub(crate) const BOXED_SUPPORT: ModeSupport = super::super::helpers::support::boxed_mode_support(
    Mode::ImageLab8,
    &RESIZE_BOXED_ARCHITECTURES,
);

// TODO(pillow-rs#3ptb): Rerun LAB Resize parity for all declared architecture
// strategies with direct carrier-byte filtering.
// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn resize(
    context: &ExecutionContext,
    selection: &StrategySelection,
    image: &RgbImage,
    width: u32,
    height: u32,
    filter: ResampleFilter,
    bounds: Option<(f64, f64, f64, f64)>,
) -> Result<RgbImage, PilError> {
    let architecture = selection.implementation.architecture;
    super::super::helpers::strategy::resize_byte_native::<_, 3>(
        context,
        selection,
        image.as_raw(),
        image.dimensions(),
        width,
        height,
        filter,
        bounds,
        || {
            let output =
                super::default::resize_impl::execute(image, width, height, filter, bounds)?;
            output_image(width, height, output.into_raw())
        },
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
                "lab8 Resize received unsupported architecture {architecture:?}"
            ))),
        },
        |bytes| output_image(width, height, bytes),
    )
}

// Pillow's LAB path passes stored channel bytes directly to Resample.c.
// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
fn output_image(width: u32, height: u32, samples: Vec<u8>) -> Result<RgbImage, PilError> {
    RgbImage::from_raw(width, height, samples)
        .ok_or_else(|| PilError::ValueError("resize_lab: failed to create output buffer".into()))
}
