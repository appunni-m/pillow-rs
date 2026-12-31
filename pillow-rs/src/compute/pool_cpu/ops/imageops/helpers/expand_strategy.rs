//! Exact-mode Expand architecture declarations and byte strategy adapter.

use crate::compute::Architecture;
use crate::compute::registry::support::{ImplementationSupport, OperationId, StrategyGuard};
use crate::raster::Mode;

pub(crate) const AVX512F_EXPAND_MIN_OUTPUT_BYTES: usize = 4_096;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) const fn expand_architectures(mode: Mode, channels: u8) -> [ImplementationSupport; 4] {
    [
        ImplementationSupport::cpu(
            OperationId::Expand,
            mode,
            Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[Architecture::Avx512F],
            StrategyGuard::ExpandAvx512F {
                channels,
                minimum_output_bytes: AVX512F_EXPAND_MIN_OUTPUT_BYTES,
            },
        ),
        ImplementationSupport::cpu(
            OperationId::Expand,
            mode,
            Architecture::Sse2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "sse2"
            )),
            &[Architecture::Sse2],
            StrategyGuard::ExpandVector { channels },
        ),
        ImplementationSupport::cpu(
            OperationId::Expand,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            StrategyGuard::ExpandVector { channels },
        ),
        ImplementationSupport::cpu(
            OperationId::Expand,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            StrategyGuard::ExpandVector { channels },
        ),
    ]
}

macro_rules! declare_expand_byte_mode {
    ($mode:ident, $channels:literal) => {
        declare_expand_byte_mode!(
            @impl
            $mode,
            $channels,
            crate::compute::registry::support::ExpandFillRule::ModeEncodedBytes
        );
    };
    ($mode:ident, $channels:literal, $fill_rule:expr $(,)?) => {
        declare_expand_byte_mode!(@impl $mode, $channels, $fill_rule);
    };
    (@impl $mode:ident, $channels:literal, $fill_rule:expr) => {
        use crate::compute::{
            Architecture, ExecutionContext,
            pool_cpu::helpers::execution::prepared::Prepared,
        };
        use crate::compute::registry::support::{
            ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
            PaletteKnowledge, StrategyInputs,
        };
        use crate::error::PilError;
        use crate::raster::{DynamicImage, Mode};

        const INPUTS: &[InputContract] = &[
            InputContract::ExpandedDimensions {
                bytes_per_pixel: $channels,
            },
            InputContract::ExpandFill($fill_rule),
        ];
        static ARCHITECTURES: [ImplementationSupport; 4] = $crate::compute::pool_cpu::ops::imageops::helpers::expand_strategy::expand_architectures(
            Mode::$mode,
            $channels,
        );
        pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
            OperationId::Expand,
            Mode::$mode,
            OutputModeRule::Preserve,
            INPUTS,
            &ARCHITECTURES,
        );

        pub(crate) enum ArchitectureStrategy<'a> {
            Default(default::Kernel<'a>),
            Vector {
                input: &'a super::Input,
                border: crate::pipeline::ExpandMargins,
                fill: (u8, u8, u8, u8),
            },
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Avx512F {
                input: &'a super::Input,
                border: crate::pipeline::ExpandMargins,
                fill: (u8, u8, u8, u8),
            },
        }

        pub(crate) struct Strategy<'a> {
            prepared: Prepared<ArchitectureStrategy<'a>>,
            input: &'a super::Input,
            border: crate::pipeline::ExpandMargins,
            fill: (u8, u8, u8, u8),
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(crate) fn prepare<'a>(
            input: &'a super::Input,
            border: crate::pipeline::ExpandMargins,
            fill: (u8, u8, u8, u8),
            ctx: &ExecutionContext,
        ) -> Result<Strategy<'a>, PilError> {
            let facts = StrategyInputs {
                width: input.width(),
                height: input.height(),
                byte_len: Some(std::mem::size_of_val(input.as_raw().as_slice())),
                palette: PaletteKnowledge::Unknown,
                request: Default::default(),
            }
            .with_expand_border(border);
            let selection = super::super::helpers::strategy::select_expand(SUPPORT, facts, ctx)?;
            let implementation = match selection.implementation.architecture {
                Architecture::Default => {
                    ArchitectureStrategy::Default(default::prepare(input, border, fill))
                }
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                Architecture::Avx512F => ArchitectureStrategy::Avx512F { input, border, fill },
                Architecture::Sse2 | Architecture::Neon | Architecture::WasmSimd128 => {
                    ArchitectureStrategy::Vector { input, border, fill }
                }
                _ => {
                    return Err(PilError::InternalError(
                        "Expand selected an undeclared architecture".into(),
                    ));
                }
            };
            Ok(Strategy {
                prepared: Prepared::new(implementation, selection),
                input,
                border,
                fill,
            })
        }

        impl Strategy<'_> {
            // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
            pub(crate) fn selection(
                &self,
            ) -> &crate::compute::registry::support::StrategySelection {
                self.prepared.selection()
            }
        }

        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
            let Strategy { prepared, input, border, fill } = strategy;
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            let selection = *prepared.selection();
            let output = match prepared.implementation {
                ArchitectureStrategy::Default(kernel) => default::execute(kernel)?,
                ArchitectureStrategy::Vector { input, border, fill } => {
                    let (output, vector_blocks, scalar_tail) =
                        super::super::helpers::expand_vector::expand_buffer(
                            input, border, $channels, fill,
                        )?;
                    crate::compute::record_pipeline_operation_path("native-copy");
                    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
                    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
                    output
                }
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                ArchitectureStrategy::Avx512F { input, border, fill } => {
                    let (output, vector_blocks, scalar_tail) =
                        super::super::helpers::expand_vector::avx512f::expand_buffer(
                            input,
                            border,
                            $channels,
                            fill,
                            Mode::$mode,
                            &selection,
                        )?;
                    crate::compute::record_pipeline_operation_path("avx512f");
                    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
                    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
                    output
                }
            };
            let mut image = DynamicImage::$mode(output);
            super::super::helpers::hidden_lanes::compose_expand_lanes(
                Mode::$mode,
                input,
                &mut image,
                border,
                fill,
            )?;
            Ok(image)
        }
    };
}

pub(crate) use declare_expand_byte_mode;
