//! Exact rgb_premultiplied8 Chops support and mode strategy.

use super::super::helpers::strategy::{
    avx512f_byte_invert_architecture, declare_byte_binary_architectures,
};
use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) const MODE: Mode = Mode::ImageRgbPremultiplied8;
const CHANNELS: u8 = 4;

declare_byte_binary_architectures!(MODE, CHANNELS);
static INVERT_ARCHITECTURES: [ImplementationSupport; 1] =
    [avx512f_byte_invert_architecture(MODE, CHANNELS)];

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
pub(crate) fn support(operation: OperationId) -> ModeSupport {
    let architectures: &[_] = if operation == OperationId::ChopsInvert {
        &INVERT_ARCHITECTURES
    } else {
        architecture_for(operation)
    };
    super::super::ops::mode_support_with_architectures(MODE, operation, architectures)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &DynamicImage,
    request: super::super::ops::ChopsRequest,
    other: Option<&DynamicImage>,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let architecture = selection.implementation.architecture;
    if matches!(request, super::super::ops::ChopsRequest::Invert) {
        return match image {
            DynamicImage::ImageRgbPremultiplied8(buffer) => match architecture {
                Architecture::Default => super::default::ops::execute(buffer, request, other),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                Architecture::Avx512F => super::avx512f::invert_impl::execute(buffer, selection)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                _ => Err(PilError::InternalError(
                    "Chops RGBa Invert selected an unsupported architecture".into(),
                )),
            },
            _ => Err(PilError::InternalError(
                "Chops mode strategy received a different raster variant".into(),
            )),
        };
    }
    if let super::super::ops::ChopsRequest::Offset { x, y } = request {
        return match image {
            DynamicImage::ImageRgbPremultiplied8(buffer) => match architecture {
                Architecture::Default => super::default::ops::execute(buffer, request, other),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                Architecture::Avx512F => super::super::helpers::offset::execute_bytes_avx512f(
                    buffer, x, y, MODE, selection,
                )
                .map(DynamicImage::ImageRgbPremultiplied8),
                Architecture::Sse2 => super::sse2::execute_offset(buffer, x, y)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                Architecture::Neon => super::neon::execute_offset(buffer, x, y)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                Architecture::WasmSimd128 => super::wasm_simd128::execute_offset(buffer, x, y)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                _ => Err(PilError::InternalError(
                    "Chops Offset selected an unsupported architecture".into(),
                )),
            },
            _ => Err(PilError::InternalError(
                "Chops mode strategy received a different raster variant".into(),
            )),
        };
    }

    match image {
        DynamicImage::ImageRgbPremultiplied8(buffer) => {
            if architecture == Architecture::Default {
                return super::default::ops::execute(buffer, request, other);
            }
            let other = match other {
                Some(
                    DynamicImage::ImageRgba8(other)
                    | DynamicImage::ImageCmyk8(other)
                    | DynamicImage::ImageRgbPremultiplied8(other)
                    | DynamicImage::ImageRgbx8(other),
                ) => Some(other),
                None => None,
                _ => {
                    return Err(PilError::InternalError(
                        "Chops vector strategy received a different secondary raster variant"
                            .into(),
                    ));
                }
            };
            match architecture {
                Architecture::Sse2 => super::sse2::execute(buffer, request, other)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                Architecture::Neon => super::neon::execute(buffer, request, other)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                Architecture::WasmSimd128 => super::wasm_simd128::execute(buffer, request, other)
                    .map(DynamicImage::ImageRgbPremultiplied8),
                _ => Err(PilError::InternalError(
                    "Chops vector strategy received an unsupported architecture".into(),
                )),
            }
        }
        _ => Err(PilError::InternalError(
            "Chops mode strategy received a different raster variant".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub(crate) fn execute_in_place(
    image: &mut DynamicImage,
    request: super::super::ops::ChopsRequest,
    other: &DynamicImage,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    let architecture = selection.implementation.architecture;
    match image {
        DynamicImage::ImageRgbPremultiplied8(_buffer) => {
            let other = match other {
                DynamicImage::ImageRgba8(other)
                | DynamicImage::ImageCmyk8(other)
                | DynamicImage::ImageRgbPremultiplied8(other)
                | DynamicImage::ImageRgbx8(other) => other,
                _ => {
                    return Err(PilError::InternalError(
                        "Chops in-place strategy received a different secondary raster variant"
                            .into(),
                    ));
                }
            };
            match architecture {
                Architecture::Sse2 => super::sse2::execute_in_place(_buffer, request, other),
                Architecture::Neon => super::neon::execute_in_place(_buffer, request, other),
                Architecture::WasmSimd128 => {
                    super::wasm_simd128::execute_in_place(_buffer, request, other)
                }
                _ => Err(PilError::InternalError(
                    "Chops in-place strategy received an unsupported architecture".into(),
                )),
            }
        }
        _ => Err(PilError::InternalError(
            "Chops in-place mode strategy received a different raster variant".into(),
        )),
    }
}
