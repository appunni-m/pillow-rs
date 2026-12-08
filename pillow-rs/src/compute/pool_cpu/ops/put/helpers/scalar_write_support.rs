//! Synchronous scalar-write support contracts for exact-mode owners.

use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OutputModeRule, RejectionKind,
};
use crate::raster::Mode;

const VALUE_AT_INPUTS: &[InputContract] = &[InputContract::CallerValidatedPixelIndex];

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
pub(crate) const fn put_data(mode: Mode, supported: bool) -> ModeSupport {
    if supported {
        match mode {
            Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F => ModeSupport::cpu_core_only(
                OperationId::PutDataValueAt,
                mode,
                OutputModeRule::Preserve,
                VALUE_AT_INPUTS,
                &[],
                "native typed PutData extends the CoreOnly multiband mode contract",
            ),
            Mode::One
            | Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageLaPremultiplied8
            | Mode::ImagePalette8
            | Mode::ImagePaletteAlpha8
            | Mode::ImageRgb8
            | Mode::ImageRgba8
            | Mode::ImageRgbPremultiplied8
            | Mode::ImageRgbx8
            | Mode::ImageCmyk8
            | Mode::ImageYCbCr8
            | Mode::ImageLab8
            | Mode::ImageHsv8
            | Mode::ImageI32
            | Mode::ImageF32
            | Mode::ImageI16
            | Mode::ImageI16L
            | Mode::ImageI16B
            | Mode::ImageI16N => ModeSupport::cpu(
                OperationId::PutDataValueAt,
                mode,
                OutputModeRule::Preserve,
                VALUE_AT_INPUTS,
                &[],
            ),
        }
    } else {
        ModeSupport::Rejected {
            mode,
            reason: "unsupported putdata mode: unknown",
            kind: RejectionKind::ValueError,
        }
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) const fn put_pixel(mode: Mode, supported: bool) -> ModeSupport {
    if supported {
        ModeSupport::serial(OperationId::PutPixelValueAt, mode, VALUE_AT_INPUTS)
    } else {
        ModeSupport::Rejected {
            mode,
            reason: "scalar putpixel value-at requires I, F, or I;16 mode",
            kind: RejectionKind::NotImplementedError,
        }
    }
}

const I16_BYTES_INPUTS: &[InputContract] = &[InputContract::CallerValidatedRawI16ByteRows];

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) const fn put_data_l16_bytes(mode: Mode, supported: bool) -> ModeSupport {
    if supported {
        ModeSupport::serial(OperationId::PutDataL16Bytes, mode, I16_BYTES_INPUTS)
    } else {
        ModeSupport::Rejected {
            mode,
            reason: "putdata I;16 storage mismatch",
            kind: RejectionKind::InternalError,
        }
    }
}

macro_rules! declare_scalar_write_support {
    ($mode:ident, $put_data:literal, $put_pixel:literal, $i16_bytes:literal $(,)?) => {
        pub(crate) const PUT_DATA_VALUE_AT_SUPPORT:
            $crate::compute::registry::support::ModeSupport =
            $crate::compute::pool_cpu::ops::put::helpers::scalar_write_support::put_data(
                $crate::raster::Mode::$mode,
                $put_data,
            );
        pub(crate) const PUT_PIXEL_VALUE_AT_SUPPORT:
            $crate::compute::registry::support::ModeSupport =
            $crate::compute::pool_cpu::ops::put::helpers::scalar_write_support::put_pixel(
                $crate::raster::Mode::$mode,
                $put_pixel,
            );
        pub(crate) const PUT_DATA_L16_BYTES_SUPPORT:
            $crate::compute::registry::support::ModeSupport =
            $crate::compute::pool_cpu::ops::put::helpers::scalar_write_support::put_data_l16_bytes(
                $crate::raster::Mode::$mode,
                $i16_bytes,
            );
    };
}

pub(crate) use declare_scalar_write_support;
