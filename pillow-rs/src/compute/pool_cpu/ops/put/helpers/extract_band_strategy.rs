//! One declaration binds band support, preparation, and concrete execution.

#[cfg(any(
    target_arch = "x86",
    target_arch = "x86_64",
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
#[allow(
    unused_macro_rules,
    reason = "architecture-specific extract implementations instantiate this arm on their target"
)]
macro_rules! execute_architecture {
    (safe, $execute:expr) => {
        $execute
    };
    (unsafe, $execute:expr) => {{
        // SAFETY: preparation selected this implementation from its declared
        // hardware/build requirements and exact native-layout/index guard.
        #[allow(unsafe_code)]
        unsafe {
            $execute
        }
    }};
}
#[cfg(any(
    target_arch = "x86",
    target_arch = "x86_64",
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) use execute_architecture;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[allow(
    unused_macro_rules,
    reason = "AVX-512F arm is used only on x86 targets"
)]
macro_rules! execute_band_architecture {
    (Avx512F, $module:ident, $safety:ident, $input:ident, $selection:ident) => {
        $crate::compute::pool_cpu::ops::put::helpers::extract_band_strategy::execute_architecture!(
            $safety,
            super::$module::extract_band_impl::execute($input, &$selection)
        )
    };
    ($arch:ident, $module:ident, $safety:ident, $input:ident, $selection:ident) => {
        $crate::compute::pool_cpu::ops::put::helpers::extract_band_strategy::execute_architecture!(
            $safety,
            super::$module::extract_band_impl::execute($input)
        )
    };
}
pub(crate) use execute_band_architecture;

macro_rules! declare_strategies {
    ($mode:ident, $rule:expr; $(
        $variant:ident, $module:ident, $cfg:meta, $requires:expr, $guard:expr, $safety:ident
    );* $(;)?) => {
        #[allow(unused_imports)]
        use crate::compute::{Architecture, ExecutionContext, registry::support::{
            InputContract, ModeSupport, OperationId,
        }};
        use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
        use crate::error::PilError;
        use crate::raster::{DynamicImage, Mode};
        use super::default::extract_band_impl as scalar;

        pub(crate) const SUPPORT: ModeSupport =
            super::super::helpers::extract_band::support(
                Mode::$mode,
                &[
                InputContract::CheckedByteDimensions {
                    bytes_per_pixel: super::super::helpers::extract_band::output_bytes_per_pixel(
                        Mode::$mode,
                    ),
                    allow_empty: true,
                },
                InputContract::ExtractBandIndex($rule),
                ],
                &[$(crate::compute::registry::support::ImplementationSupport::cpu(
                OperationId::ExtractBand, Mode::$mode, Architecture::$variant, cfg!($cfg),
                $requires, $guard,
                ),)*],
            );

        pub(crate) enum ArchitectureStrategy<'a> {
            Default(scalar::Kernel<'a>),
            $(#[cfg($cfg)] $variant(super::$module::extract_band_impl::Kernel<'a>),)*
        }
        pub(crate) type Strategy<'a> = Prepared<ArchitectureStrategy<'a>>;


        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        #[inline]
        pub(crate) fn prepare<'a>(input: &'a scalar::Input, index: u8, ctx: &ExecutionContext)
            -> Result<Strategy<'a>, PilError> {
            let facts = super::super::helpers::extract_band::facts(input, index);
            let selection = SUPPORT.select(ctx, facts)?;
            let input = scalar::prepare(input, index)?;
            let implementation = match selection.implementation.architecture {
                Architecture::Default => ArchitectureStrategy::Default(input),
                $(#[cfg($cfg)] Architecture::$variant =>
                    ArchitectureStrategy::$variant(super::$module::extract_band_impl::prepare(input)),)*
                _ => return Err(PilError::InternalError("unbound ExtractBand strategy".into())),
            };
            Ok(Prepared::new(implementation, selection))
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        #[inline]
        pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
                let _selection = *strategy.selection();
                match strategy.implementation {
                    ArchitectureStrategy::Default(input) => scalar::execute(input),
                    $(#[cfg($cfg)] ArchitectureStrategy::$variant(input) =>
                        $crate::compute::pool_cpu::ops::put::helpers::extract_band_strategy::execute_band_architecture!(
                            $variant, $module, $safety, input, _selection
                        ),)*
                }
        }
    };
}
pub(crate) use declare_strategies;

macro_rules! declare_into {
    ($channels:literal) => {
        declare_into!(@implementation $channels, output;);
    };
    ($channels:literal, sse2) => {
        declare_into!(@implementation $channels, output;
            #[cfg(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "sse2",
            ))]
            ArchitectureStrategy::Sse2(input) => {
                super::super::helpers::extract_band_vector::sse2_into::<_, $channels>(
                    input, output,
                )
            },
        );
    };
    (@implementation $channels:literal, $output:ident; $($sse2_arm:tt)*) => {
        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        #[allow(unsafe_code)]
        pub(crate) fn execute_into(
            strategy: Strategy<'_>,
            $output: &mut [u8],
        ) -> Result<(u64, u64, &'static str), PilError> {
            match strategy.implementation {
                ArchitectureStrategy::Default(input) => {
                    super::super::helpers::extract_band::grouped_into::<_, $channels>(input, $output)
                }
                #[cfg(any(
                    target_arch = "x86_64",
                    all(target_arch = "x86", target_feature = "ssse3"),
                ))]
                ArchitectureStrategy::Ssse3(input) => {
                    #[cfg(target_arch = "x86_64")]
                    {
                        // SAFETY: preparation selected this strategy only after
                        // checking SSE2/SSSE3 and exact source, output, and index
                        // guards. The shared image borrow and exclusive output
                        // slice cannot alias through safe Rust.
                        unsafe {
                            super::super::helpers::extract_band_vector::ssse3_into::<_, $channels>(
                                input, $output,
                            )
                        }
                    }
                    #[cfg(target_arch = "x86")]
                    {
                        super::super::helpers::extract_band_vector::portable_into::<_, $channels>(
                            input, $output,
                        )
                    }
                }
                $($sse2_arm)*
                #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
                ArchitectureStrategy::WasmSimd128(input) => {
                    super::super::helpers::extract_band_vector::portable_into::<_, $channels>(
                        input, $output,
                    )
                }
                #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
                ArchitectureStrategy::Neon(input) => {
                    super::super::helpers::extract_band_vector::neon_into::<_, $channels>(
                        input, $output,
                    )
                }
            }
        }
    };
}
pub(crate) use declare_into;
