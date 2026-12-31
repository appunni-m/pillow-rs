//! Exact la_premultiplied8 Chops support and mode strategy.
//!
//! Invert and raw-byte Offset have AVX-512F strategies for this mode.

use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) const MODE: Mode = Mode::ImageLaPremultiplied8;
const CHANNELS: u8 = 2;
static INVERT_ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::strategy::avx512f_byte_invert_architecture(MODE, CHANNELS)];
static OFFSET_ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::strategy::avx512f_offset_bytes_architecture(MODE, CHANNELS)];

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
// Scope: La ChopsAdd is Default-only, so no vector in-place route is selected.
pub(crate) fn support(operation: OperationId) -> ModeSupport {
    let architectures: &[_] = match operation {
        OperationId::ChopsInvert => &INVERT_ARCHITECTURES,
        OperationId::ChopsOffset => &OFFSET_ARCHITECTURES,
        _ => &[],
    };
    super::super::ops::mode_support_with_architectures(MODE, operation, architectures)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
// Scope: La ChopsAdd enforces its declared Default strategy.
pub(crate) fn execute(
    image: &DynamicImage,
    request: super::super::ops::ChopsRequest,
    other: Option<&DynamicImage>,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    match image {
        DynamicImage::ImageLaPremultiplied8(buffer) => match request {
            super::super::ops::ChopsRequest::Offset { x: _x, y: _y } => {
                match selection.implementation.architecture {
                    Architecture::Default => super::default::ops::execute(buffer, request, other),
                    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                    Architecture::Avx512F => super::super::helpers::offset::execute_bytes_avx512f(
                        buffer, _x, _y, MODE, selection,
                    )
                    .map(DynamicImage::ImageLaPremultiplied8),
                    _ => Err(PilError::InternalError(
                        "Chops La Offset selected an unsupported architecture".into(),
                    )),
                }
            }
            super::super::ops::ChopsRequest::Invert => {
                match selection.implementation.architecture {
                    Architecture::Default => super::default::ops::execute(buffer, request, other),
                    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                    Architecture::Avx512F => {
                        super::avx512f::invert_impl::execute(buffer, selection)
                            .map(DynamicImage::ImageLaPremultiplied8)
                    }
                    _ => Err(PilError::InternalError(
                        "Chops La Invert selected an unsupported architecture".into(),
                    )),
                }
            }
            _ => {
                super::super::helpers::strategy::require_default_selection(selection, MODE)?;
                super::default::ops::execute(buffer, request, other)
            }
        },
        _ => Err(PilError::InternalError(
            "Chops mode strategy received a different raster variant".into(),
        )),
    }
}
