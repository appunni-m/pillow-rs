//! ImageF32 semantics composed with its serial architecture strategy.

use super::default::grayscale_impl;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::{
    Architecture, ExecutionContext,
    registry::support::{
        ImplementationSupport, ModeSupport, OperationId, OutputModeRule, PaletteKnowledge,
        StrategyGuard, StrategyInputs,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

// VERIFY: source=reviewed@2026-12-15; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Grayscale,
    Mode::ImageF32,
    OutputModeRule::Fixed(Mode::ImageLuma8),
    &[],
    &ARCHITECTURES,
);

static ARCHITECTURES: [ImplementationSupport; 2] = [
    ImplementationSupport::cpu(
        OperationId::Grayscale,
        Mode::ImageF32,
        Architecture::Neon,
        cfg!(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        )),
        &[Architecture::Neon],
        StrategyGuard::NativePointwiseBytesAtLeast {
            channels: 4,
            minimum_bytes: 64,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::Grayscale,
        Mode::ImageF32,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::NativePointwiseBytesAtLeast {
            channels: 4,
            minimum_bytes: 64,
        },
    ),
];

// TODO(pillow-rs#3ptb): add target-only direct Grayscale cases for 15/16/17
// pixels and selected/fallback receipts. Python ImageOps.grayscale calls Convert.

pub(crate) enum ArchitectureStrategy<'a> {
    Default(grayscale_impl::Kernel<'a>),
    #[cfg(all(
        target_arch = "aarch64",
        target_feature = "neon",
        target_endian = "little"
    ))]
    Neon(grayscale_impl::Kernel<'a>),
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    Avx512F(grayscale_impl::Kernel<'a>),
}
pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;

// VERIFY: source=reviewed@2027-01-02/neon-f-l; parity=pass@2027-01-02/native-f-l; benchmark=pending
pub(crate) fn prepare<'a>(
    input: &'a grayscale_impl::Input,
    ctx: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let implementation = grayscale_impl::prepare(input);
    let facts = StrategyInputs {
        width: input.width(),
        height: input.height(),
        byte_len: Some(input.as_raw().len()),
        palette: PaletteKnowledge::Unknown,
        request: Default::default(),
    };
    let selection = SUPPORT.select(ctx, facts)?;
    let strategy = match selection.implementation.architecture {
        Architecture::Default => ArchitectureStrategy::Default(implementation),
        #[cfg(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ))]
        Architecture::Neon
            if selection.guard
                == (StrategyGuard::NativePointwiseBytesAtLeast {
                    channels: 4,
                    minimum_bytes: 64,
                }) =>
        {
            ArchitectureStrategy::Neon(implementation)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        Architecture::Avx512F
            if selection.guard
                == (StrategyGuard::NativePointwiseBytesAtLeast {
                    channels: 4,
                    minimum_bytes: 64,
                }) =>
        {
            ArchitectureStrategy::Avx512F(implementation)
        }
        _ => {
            return Err(PilError::InternalError(
                "Grayscale selected an undeclared F architecture".into(),
            ));
        }
    };
    Ok(Prepared::new(strategy, selection))
}

// VERIFY: source=reviewed@2027-01-02/neon-f-l; parity=pass@2027-01-02/native-f-l; benchmark=pending
#[allow(
    unsafe_code,
    reason = "prepared AVX-512F strategy validates host support"
)]
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    match strategy.implementation {
        #[cfg(all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ))]
        ArchitectureStrategy::Neon(input) => {
            super::neon::grayscale_impl::execute(input).map(DynamicImage::ImageLuma8)
        }
        ArchitectureStrategy::Default(input) => {
            grayscale_impl::execute(input).map(DynamicImage::ImageLuma8)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        ArchitectureStrategy::Avx512F(input) => {
            // SAFETY: `prepare` creates this variant only after AVX-512F guard selection.
            unsafe {
                crate::compute::pool_cpu::ops::grayscale::f32::avx512f::grayscale_impl::execute(
                    input,
                )
            }
            .map(DynamicImage::ImageLuma8)
        }
    }
}
