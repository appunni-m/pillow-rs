//! RGB8 source-mode support and architecture selection for Convert.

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

const SSE2_AVAILABLE: bool = cfg!(any(
    target_arch = "x86_64",
    all(target_arch = "x86", target_feature = "sse2")
));
const WASM_SIMD128_AVAILABLE: bool = cfg!(all(target_arch = "wasm32", target_feature = "simd128"));
const AVX512F_AVAILABLE: bool = cfg!(any(target_arch = "x86", target_arch = "x86_64"));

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
    Mode::ImageLaPremultiplied8,
    Mode::ImageRgb8,
    Mode::ImageLab8,
    Mode::ImageRgba8,
    Mode::ImageRgbPremultiplied8,
    Mode::ImageRgbx8,
    Mode::ImageCmyk8,
    Mode::ImageYCbCr8,
    Mode::ImageHsv8,
    Mode::ImageI32,
    Mode::ImageF32,
];
// TODO(pillow-rs#3ptb): verify RGB24-to-L/LA/La/HSV/I;16/I/F/YCbCr/four-byte
// output, mode selection, and fallback receipts; keep AVX-512F only when
// complete-call timing improves against Default.
const CORE_ONLY_TARGETS: &[Mode] = &[];
const INPUTS: &[InputContract] = &[InputContract::ConvertTarget {
    targets: TARGETS,
    core_only_targets: CORE_ONLY_TARGETS,
    core_only_reason: None,
    rejection_reason: "image has wrong mode",
}];

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
static ARCHITECTURES: [ImplementationSupport; 51] = [
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageLuma8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageLumaA8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageLaPremultiplied8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageHsv8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertBinaryAvx512F {
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageCmyk8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageRgba8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageRgbPremultiplied8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageRgbx8,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16L,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16B,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageI16N,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertRgb24Avx512F {
            target_mode: Mode::ImageYCbCr8,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageI32,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx512F,
        AVX512F_AVAILABLE,
        &[Architecture::Avx512F],
        StrategyGuard::ConvertFourByteAvx512F {
            target_mode: Mode::ImageF32,
            source_bytes_per_pixel: 3,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Avx2,
        cfg!(any(
            target_arch = "x86_64",
            all(target_arch = "x86", target_feature = "avx2")
        )),
        if cfg!(any(target_arch = "x86_64", target_feature = "ssse3")) {
            &[Architecture::Sse2, Architecture::Ssse3, Architecture::Avx2]
        } else {
            &[Architecture::Sse2, Architecture::Avx2]
        },
        StrategyGuard::ConvertTargetMode(Mode::ImageLuma8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Ssse3,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "ssse3",
            not(target_feature = "avx2")
        )),
        &[Architecture::Sse2, Architecture::Ssse3],
        StrategyGuard::ConvertTargetMode(Mode::ImageLuma8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        cfg!(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2",
            not(target_feature = "ssse3"),
            not(target_feature = "avx2")
        )),
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageLuma8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageLuma8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(all(target_arch = "aarch64", target_feature = "neon")),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageLuma8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageLumaA8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageLumaA8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageLumaA8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageLaPremultiplied8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageLaPremultiplied8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageLaPremultiplied8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageCmyk8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageCmyk8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageCmyk8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageYCbCr8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageYCbCr8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageYCbCr8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageHsv8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageHsv8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageHsv8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageI32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageI32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageI32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageF32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageF32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageF32),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgba8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgba8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgba8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgbPremultiplied8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgbPremultiplied8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgbPremultiplied8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Sse2,
        SSE2_AVAILABLE,
        &[Architecture::Sse2],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgbx8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        &[Architecture::Neon],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgbx8),
    ),
    ImplementationSupport::cpu(
        OperationId::Convert,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        WASM_SIMD128_AVAILABLE,
        &[Architecture::WasmSimd128],
        StrategyGuard::ConvertTargetMode(Mode::ImageRgbx8),
    ),
];

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Convert,
    Mode::ImageRgb8,
    OutputModeRule::ByTargetModeWithPalette,
    INPUTS,
    &ARCHITECTURES,
);

/// Executes a concrete non-binary RGB8 strategy selected from `SUPPORT`.
///
/// # Safety
///
/// `selection` must come from [`SUPPORT`] for this RGB8 source and non-One
/// target, with capabilities checked by the same execution context. Target-One
/// requests dispatch through `execute_binary`.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[allow(
    unsafe_code,
    reason = "architecture dispatch relies on the validated Convert strategy selection"
)]
pub(crate) unsafe fn execute(
    source: &RgbImage,
    target: Mode,
    selection: StrategySelection,
) -> Result<DynamicImage, PilError> {
    let mut output = match selection.implementation.architecture {
        Architecture::Default => super::default::convert_impl::execute(source, target),
        #[cfg(any(
            target_arch = "x86_64",
            all(target_arch = "x86", target_feature = "sse2")
        ))]
        Architecture::Sse2 => super::sse2::convert_impl::execute(source, target),
        #[cfg(all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "ssse3",
            not(target_feature = "avx2")
        ))]
        Architecture::Ssse3 if target == Mode::ImageLuma8 => {
            super::ssse3::convert_impl::execute(source)
        }
        #[cfg(any(
            target_arch = "x86_64",
            all(target_arch = "x86", target_feature = "avx2")
        ))]
        Architecture::Avx2 if target == Mode::ImageLuma8 => {
            // SAFETY: SUPPORT admits this route only with its AVX2 requirements.
            unsafe { super::avx2::convert_impl::execute(source) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(
                target,
                Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
            ) =>
        {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::i16_impl::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F if matches!(target, Mode::ImageI32 | Mode::ImageF32) => {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::numeric_impl::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F if target == Mode::ImageLuma8 => {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::luma_impl::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(target, Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8) =>
        {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::luma_alpha_impl::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if matches!(
                target,
                Mode::ImageCmyk8
                    | Mode::ImageRgba8
                    | Mode::ImageRgbPremultiplied8
                    | Mode::ImageRgbx8
            ) =>
        {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::four_byte_impl::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F if target == Mode::ImageYCbCr8 => {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::ycbcr_impl::execute(source, target, selection) }
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F if target == Mode::ImageHsv8 => {
            // SAFETY: SUPPORT admits this mode-owned leaf only with AVX-512F.
            unsafe { super::avx512f::hsv_impl::execute(source, target, selection) }
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Architecture::WasmSimd128 => super::wasm_simd128::convert_impl::execute(source, target),
        #[cfg(target_arch = "aarch64")]
        Architecture::Neon => {
            // SAFETY: SUPPORT admits NEON only for the current aarch64 execution context.
            unsafe { super::neon::convert_impl::execute(source, target) }
        }
        _ => Err(PilError::InternalError(
            "Convert selected an undeclared RGB8 architecture".into(),
        )),
    }?;
    crate::compute::pool_cpu::ops::color::helpers::convert::physical_lanes::
        preserve_compact_rgb_lane(source, target, &mut output)?;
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
            "Convert selected an undeclared RGB8 palette architecture".into(),
        )),
    }
}
