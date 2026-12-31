//! Exact rgba32f Chops support and mode strategy.

use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, StrategySelection,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

pub(crate) const MODE: Mode = Mode::ImageRgba32F;
const INVERT_BYTES_PER_PIXEL: u8 = 16;
const INVERT_SAMPLE_BYTES: u8 = 4;
const OFFSET_BYTES_PER_PIXEL: u8 = 16;
static INVERT_ARCHITECTURES: [ImplementationSupport; 1] = [
    super::super::helpers::strategy::avx512f_typed_invert_architecture(
        MODE,
        INVERT_BYTES_PER_PIXEL,
        INVERT_SAMPLE_BYTES,
    ),
];
static OFFSET_ARCHITECTURES: [ImplementationSupport; 1] = [
    super::super::helpers::strategy::avx512f_offset_bytes_architecture(
        MODE,
        OFFSET_BYTES_PER_PIXEL,
    ),
];

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn support(operation: OperationId) -> ModeSupport {
    let architectures: &[_] = match operation {
        OperationId::ChopsInvert => &INVERT_ARCHITECTURES,
        OperationId::ChopsOffset => &OFFSET_ARCHITECTURES,
        _ => &[],
    };
    super::super::ops::mode_support_with_architectures(MODE, operation, architectures)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &DynamicImage,
    request: super::super::ops::ChopsRequest,
    _other: Option<&DynamicImage>,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let DynamicImage::ImageRgba32F(buffer) = image else {
        return Err(PilError::InternalError(
            "Chops mode strategy received a different raster variant".into(),
        ));
    };
    match request {
        super::super::ops::ChopsRequest::Offset { x, y } => {
            #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
            let _ = (x, y);
            match selection.implementation.architecture {
                Architecture::Default => super::default::ops::execute(buffer, request),
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                Architecture::Avx512F => super::super::helpers::offset::execute_samples_avx512f(
                    buffer,
                    x,
                    y,
                    MODE,
                    selection,
                    crate::compute::registry::support::StrategyGuard::ChopsOffsetAvx512FBytes {
                        channels: OFFSET_BYTES_PER_PIXEL,
                    },
                )
                .map(DynamicImage::ImageRgba32F),
                _ => Err(PilError::InternalError(
                    "Chops RGBA32F Offset selected an unsupported architecture".into(),
                )),
            }
        }
        super::super::ops::ChopsRequest::Invert => match selection.implementation.architecture {
            Architecture::Default => super::default::ops::execute(buffer, request),
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Architecture::Avx512F => {
                super::super::helpers::strategy::require_avx512f_typed_invert_selection(
                    selection,
                    MODE,
                    INVERT_BYTES_PER_PIXEL,
                    INVERT_SAMPLE_BYTES,
                )?;
                super::avx512f::invert_impl::execute(buffer, selection)
                    .map(DynamicImage::ImageRgba32F)
            }
            _ => Err(PilError::InternalError(
                "Chops RGBA32F Invert selected an unsupported architecture".into(),
            )),
        },
        _ => {
            super::super::helpers::strategy::require_default_selection(selection, MODE)?;
            super::default::ops::execute(buffer, request)
        }
    }
}
