//! Exact rgba8 Chops support and mode strategy.

use super::super::helpers::strategy::{
    declare_byte_binary_architectures, declare_byte_invert_architectures,
};
use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) const MODE: Mode = Mode::ImageRgba8;
const CHANNELS: u8 = 4;

declare_byte_binary_architectures!(MODE, CHANNELS);
declare_byte_invert_architectures!(MODE, CHANNELS);

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn support(operation: OperationId) -> ModeSupport {
    let architectures: &[_] = match operation {
        OperationId::ChopsInvert => &INVERT_ARCHITECTURES,
        _ => architecture_for(operation),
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
    if let super::super::ops::ChopsRequest::Offset { x, y } = request {
        return match image {
            DynamicImage::ImageRgba8(buffer) => match architecture {
                Architecture::Default => super::default::ops::execute(buffer, request, other),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                Architecture::Avx512F => super::super::helpers::offset::execute_bytes_avx512f(
                    buffer, x, y, MODE, selection,
                )
                .map(DynamicImage::ImageRgba8),
                Architecture::Sse2 => {
                    super::sse2::execute_offset(buffer, x, y).map(DynamicImage::ImageRgba8)
                }
                Architecture::Neon => {
                    super::neon::execute_offset(buffer, x, y).map(DynamicImage::ImageRgba8)
                }
                Architecture::WasmSimd128 => {
                    super::wasm_simd128::execute_offset(buffer, x, y).map(DynamicImage::ImageRgba8)
                }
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
        DynamicImage::ImageRgba8(buffer) => {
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
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                Architecture::Avx512F => super::avx512f::execute(buffer, request, other, selection)
                    .map(DynamicImage::ImageRgba8),
                Architecture::Sse2 => {
                    super::sse2::execute(buffer, request, other).map(DynamicImage::ImageRgba8)
                }
                Architecture::Neon => {
                    super::neon::execute(buffer, request, other).map(DynamicImage::ImageRgba8)
                }
                Architecture::WasmSimd128 => super::wasm_simd128::execute(buffer, request, other)
                    .map(DynamicImage::ImageRgba8),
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

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn execute_fused(
    image: &DynamicImage,
    other: &DynamicImage,
    selection: &StrategySelection,
) -> Result<super::super::helpers::fusion::FusedChopsOutput, PilError> {
    let architecture = selection.implementation.architecture;
    let (image, other) = match (image, other) {
        (DynamicImage::ImageRgba8(image), DynamicImage::ImageRgba8(other)) => (image, other),
        _ => {
            return Err(PilError::InternalError(
                "Chops fusion received a different raster variant".into(),
            ));
        }
    };
    match architecture {
        Architecture::Default => super::default::ops::execute_fused(image, other),
        Architecture::Sse2 => super::sse2::execute_fused(image, other)
            .map(|output| output.map_image(DynamicImage::ImageRgba8)),
        Architecture::Neon => super::neon::execute_fused(image, other)
            .map(|output| output.map_image(DynamicImage::ImageRgba8)),
        Architecture::WasmSimd128 => super::wasm_simd128::execute_fused(image, other)
            .map(|output| output.map_image(DynamicImage::ImageRgba8)),
        _ => Err(PilError::InternalError(
            "Chops fusion received an unsupported architecture".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn execute_in_place(
    image: &mut DynamicImage,
    request: super::super::ops::ChopsRequest,
    other: &DynamicImage,
    selection: &StrategySelection,
) -> Result<(), PilError> {
    let architecture = selection.implementation.architecture;
    match image {
        DynamicImage::ImageRgba8(buffer) => {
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
                Architecture::Sse2 => super::sse2::execute_in_place(buffer, request, other),
                Architecture::Neon => super::neon::execute_in_place(buffer, request, other),
                Architecture::WasmSimd128 => {
                    super::wasm_simd128::execute_in_place(buffer, request, other)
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
