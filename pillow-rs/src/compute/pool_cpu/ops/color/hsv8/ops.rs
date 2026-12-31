//! HSV8 source-mode support and architecture selection for Convert.

crate::compute::pool_cpu::ops::color::helpers::convert::binary::declare_mode_strategy_avx512f!(
    crate::raster::RgbImage,
    super::default::convert_impl::execute_binary,
    super::avx512f::convert_impl::execute_binary
);

use crate::compute::{
    Architecture,
    registry::support::{
        ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
        StrategyGuard, StrategySelection,
    },
};
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, Mode, RgbImage};

const TARGETS: &[Mode] = &[
    Mode::One,
    Mode::ImageLuma8,
    Mode::ImageLumaA8,
    Mode::ImagePalette8,
    Mode::ImagePaletteAlpha8,
    Mode::ImageI16,
    Mode::ImageI16L,
    Mode::ImageI16B,
    Mode::ImageI16N,
    Mode::ImageRgb8,
    Mode::ImageRgbx8,
    Mode::ImageLaPremultiplied8,
    Mode::ImageRgbPremultiplied8,
    Mode::ImageLab8,
    Mode::ImageRgba8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageHsv8,
    Mode::ImageI32,
    Mode::ImageF32,
];
// AVX-512F handles One, RGB/YCbCr, L/LA/La, I;16, I/F, and four-byte outputs.
const CORE_ONLY_TARGETS: &[Mode] = &[];
// TODO(pillow-rs#3ptb): HSV-to-LAB remains on Default. A native candidate must
// fuse HSV factor lookup, six-way tetrahedral vertex selection, four 33^3 LUT
// gathers, and three i64 fixed-point interpolations without changing rounding;
// retain it only after native full-call timing shows a gain.
// TODO(pillow-rs#3ptb): P/PA remain on Default. No-dither mapping uses a lazy
// thread-local palette cache whose first-use allocation order is observable;
// Floyd–Steinberg mapping is row-dependent. Preserve both contracts and output
// allocation order before considering a vector candidate.
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: TARGETS,
    core_only_targets: CORE_ONLY_TARGETS,
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImageHsv8,
    OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

const AVX512F_AVAILABLE: bool = cfg!(any(target_arch = "x86", target_arch = "x86_64"));

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn avx512f_rgb24_target(target_mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageHsv8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F { target_mode },
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
const fn avx512f_four_byte_target(target_mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageHsv8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode,
            source_bytes_per_pixel: 3,
        },
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 16] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageHsv8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 3,
        },
    ),
    avx512f_rgb24_target(Mode::ImageRgb8),
    avx512f_rgb24_target(Mode::ImageYCbCr8),
    avx512f_rgb24_target(Mode::ImageLuma8),
    avx512f_rgb24_target(Mode::ImageLumaA8),
    avx512f_rgb24_target(Mode::ImageLaPremultiplied8),
    avx512f_rgb24_target(Mode::ImageI16),
    avx512f_rgb24_target(Mode::ImageI16L),
    avx512f_rgb24_target(Mode::ImageI16B),
    avx512f_rgb24_target(Mode::ImageI16N),
    avx512f_four_byte_target(Mode::ImageI32),
    avx512f_four_byte_target(Mode::ImageF32),
    avx512f_four_byte_target(Mode::ImageRgba8),
    avx512f_four_byte_target(Mode::ImageRgbx8),
    avx512f_four_byte_target(Mode::ImageCmyk8),
    avx512f_four_byte_target(Mode::ImageRgbPremultiplied8),
];

/// Executes the selected HSV mode strategy.
///
/// # Safety
/// `selection` must come from HSV Convert admission with the same source,
/// target, and injected context; any AVX-512F selection must be host-supported.
#[allow(
    unsafe_code,
    reason = "the retained strategy selection proves architecture-specific Convert preconditions"
)]
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let mut output = match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertRgb24Avx512F {
                    target_mode: Mode::ImageRgb8,
                }) =>
        {
            // SAFETY: Convert admission validated the target guard and the
            // injected context confirmed AVX-512F on this host.
            unsafe { super::avx512f::rgb24_output::execute(source, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertRgb24Avx512F {
                    target_mode: Mode::ImageYCbCr8,
                }) =>
        {
            // SAFETY: Convert admission validated the target guard and the
            // injected context confirmed AVX-512F on this host.
            unsafe { super::avx512f::ycbcr_output::execute(source, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertRgb24Avx512F {
                    target_mode: target,
                }) =>
        {
            // SAFETY: this operation was selected by Convert admission from
            // the same source, target, and AVX-512F-capable injected context.
            unsafe { super::avx512f::luma_output::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(target, Mode::ImageI32 | Mode::ImageF32)
                && selection.guard
                    == (StrategyGuard::ConvertFourByteAvx512F {
                        target_mode: target,
                        source_bytes_per_pixel: 3,
                    }) =>
        {
            // SAFETY: this operation was selected by Convert admission from
            // the same source, target, and AVX-512F-capable injected context.
            unsafe { super::avx512f::numeric_output::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::ConvertFourByteAvx512F {
                    target_mode: target,
                    source_bytes_per_pixel: 3,
                }) =>
        {
            super::avx512f::four_byte::execute(source, target, selection)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared HSV8 architecture".into(),
        )),
    }?;
    super::super::helpers::convert::physical_lanes::preserve_compact_rgb_lane(
        source,
        target,
        &mut output,
    )?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &RgbImage,
    target: Mode,
    dither: Option<DitherMethod>,
    selection: StrategySelection,
) -> Result<super::super::ops::PreparedConvertOutput, PilError> {
    match selection.implementation.architecture {
        Architecture::Default => {
            super::default::convert_impl::execute_palette_target(source, target, dither)
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared HSV palette architecture".into(),
        )),
    }
}
