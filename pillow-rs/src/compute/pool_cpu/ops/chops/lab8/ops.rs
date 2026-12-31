//! Exact lab8 Chops support and mode strategy.

use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) const MODE: Mode = Mode::ImageLab8;
const CHANNELS: u8 = 3;
static INVERT_ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::strategy::avx512f_byte_invert_architecture(MODE, CHANNELS)];
static OFFSET_ARCHITECTURES: [ImplementationSupport; 1] =
    [super::super::helpers::strategy::avx512f_offset_bytes_architecture(MODE, CHANNELS)];

// Pillow 13's byte Chops contract accepts matching band counts and preserves
// the primary mode, so LAB belongs to the Pillow-defined three-band group.
// This exact-mode owner keeps LAB binary arithmetic on Default; Offset is a
// separate raw-byte copy strategy.
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
// Scope: LAB Chops binaries use Pillow's three-band contract and Default.
// TODO(pillow-rs#3ptb): refresh LAB-primary and LAB-secondary raw-byte Chops
// parity plus selected/fallback receipts after removing the obsolete chroma path.
pub(crate) fn support(operation: OperationId) -> ModeSupport {
    let architectures: &[_] = match operation {
        OperationId::ChopsInvert => &INVERT_ARCHITECTURES,
        OperationId::ChopsOffset => &OFFSET_ARCHITECTURES,
        _ => &[],
    };
    super::super::ops::mode_support_with_architectures(MODE, operation, architectures)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
// Scope: LAB ChopsAdd enforces its declared Default strategy.
pub(crate) fn execute(
    image: &DynamicImage,
    request: super::super::ops::ChopsRequest,
    other: Option<&DynamicImage>,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    match image {
        DynamicImage::ImageLab8(buffer) => match request {
            super::super::ops::ChopsRequest::Offset { x: _x, y: _y } => {
                match selection.implementation.architecture {
                    Architecture::Default => super::default::ops::execute(buffer, request, other),
                    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                    Architecture::Avx512F => super::super::helpers::offset::execute_bytes_avx512f(
                        buffer, _x, _y, MODE, selection,
                    )
                    .map(DynamicImage::ImageLab8),
                    _ => Err(PilError::InternalError(
                        "Chops LAB Offset selected an unsupported architecture".into(),
                    )),
                }
            }
            super::super::ops::ChopsRequest::Invert => {
                match selection.implementation.architecture {
                    Architecture::Default => super::default::ops::execute(buffer, request, other),
                    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                    Architecture::Avx512F => {
                        super::avx512f::invert_impl::execute(buffer, selection)
                            .map(DynamicImage::ImageLab8)
                    }
                    _ => Err(PilError::InternalError(
                        "Chops LAB Invert selected an unsupported architecture".into(),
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
