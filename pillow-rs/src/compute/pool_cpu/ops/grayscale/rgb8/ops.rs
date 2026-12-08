//! Mode semantics composed with context-selected concrete architecture strategies.

use super::default::grayscale_impl;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::{
    Architecture, ExecutionContext,
    registry::support::{
        ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
        PaletteKnowledge, StrategyGuard, StrategyInputs,
    },
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

const AVX2_REQUIREMENTS: &[Architecture] =
    if cfg!(any(target_arch = "x86_64", target_feature = "ssse3")) {
        &[Architecture::Sse2, Architecture::Ssse3, Architecture::Avx2]
    } else {
        &[Architecture::Sse2, Architecture::Avx2]
    };

macro_rules! declare_architectures {
    ($($variant:ident, $cfg:meta, $requirements:expr, $guard:ident, $run:expr, $path:literal);+ $(;)?) => {
        pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
            OperationId::Grayscale, Mode::ImageRgb8,
            OutputModeRule::Fixed(Mode::ImageLuma8),
            &[InputContract::CheckedByteDimensions { bytes_per_pixel: 1, allow_empty: true }], &[
                $(ImplementationSupport::cpu(OperationId::Grayscale, Mode::ImageRgb8,
                    Architecture::$variant, cfg!($cfg), $requirements,
                    StrategyGuard::$guard { channels: 3 }),)+
            ],
        );

        pub(crate) enum ArchitectureStrategy<'a> {
            Default(grayscale_impl::Kernel<'a>),
            $(#[cfg($cfg)] $variant(grayscale_impl::Kernel<'a>),)+
        }
        pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;


        // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
        pub(crate) fn prepare<'a>(input: &'a grayscale_impl::Input, ctx: &ExecutionContext)
            -> Result<Strategy<'a>, PilError> {
            let facts = StrategyInputs { width: input.width(), height: input.height(),
                byte_len: Some(input.as_raw().len()), palette: PaletteKnowledge::Unknown, request: Default::default() };
            let selection = SUPPORT.select(ctx, facts)?;
            let input = grayscale_impl::prepare(input)?;
            let implementation = match selection.implementation.architecture {
                Architecture::Default => ArchitectureStrategy::Default(input),
                $(#[cfg($cfg)] Architecture::$variant => ArchitectureStrategy::$variant(input),)+
                _ => return Err(PilError::InternalError("unbound grayscale strategy".into())),
            };
            Ok(Prepared::new(implementation, selection))
        }

        // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
        pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
                let output = match strategy.implementation {
                    ArchitectureStrategy::Default(input) => grayscale_impl::execute(input),
                    $(#[cfg($cfg)] ArchitectureStrategy::$variant(input) => {
                        let width = input.input.width();
                        let height = input.input.height();
                        super::super::helpers::luma::vector_output(width, height, ($run)(input), $path)
                    },)+
                }?;
                Ok(DynamicImage::ImageLuma8(output))
        }
    };
}

declare_architectures! {
    Avx2, any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "avx2")),
        AVX2_REQUIREMENTS, NativeBytes,
        |input: grayscale_impl::Kernel<'_>| {
            #[cfg(target_arch = "x86_64")]
            let output = {
                // SAFETY: preparation checks every declared instruction requirement.
                // Complete source blocks and initialized padded tails bound all loads.
                #[allow(unsafe_code)]
                let (bytes, blocks) = unsafe { super::avx2::grayscale_impl::execute(
                    input.input.as_raw(), input.dimensions.total_pixels()) }?;
                Ok::<_, PilError>((bytes, blocks, 0))
            };
            #[cfg(target_arch = "x86")]
            let output = Ok(super::avx2::grayscale_wide_impl::execute(input));
            output
        }, "vector";
    Ssse3, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "ssse3", not(target_feature = "avx2")), &[Architecture::Sse2, Architecture::Ssse3], NativeBytes,
        super::ssse3::grayscale_impl::execute, "vector";
    Sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2", not(target_feature = "ssse3"), not(target_feature = "avx2")), &[Architecture::Sse2], NativeBytes,
        super::sse2::grayscale_impl::execute, "vector";
    WasmSimd128, all(target_arch = "wasm32", target_feature = "simd128"), &[Architecture::WasmSimd128], NativeBytes,
        super::wasm_simd128::grayscale_impl::execute, "vector";
    Neon, all(target_arch = "aarch64", target_feature = "neon"), &[Architecture::Neon], NativeBytes,
        |input: grayscale_impl::Kernel<'_>| {
                    super::neon::grayscale_impl::execute(
                        input.input.as_raw(), input.dimensions.total_pixels())
                        .map(|(bytes, blocks)| (bytes, blocks, 0))
        }, "vector";
}
