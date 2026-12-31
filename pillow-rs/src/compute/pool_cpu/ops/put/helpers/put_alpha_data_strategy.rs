//! Linked source and mask strategies for the original image-backed alpha operation.

// TODO(pillow-rs#fvsp): freeze output and fallback cases plus benchmark
// workloads for the existing AVX-512F PutAlphaData routes in all 20 supported
// mode owners. Assess BW/VBMI candidates after those full-call measurements;
// La/RGBa keep their exact 2/4-byte guards and still need parity evidence.

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending

macro_rules! alpha_data_minimum {
    ($default:literal) => {
        $default
    };
    ($default:literal, $specific:literal) => {
        $specific
    };
}
pub(crate) use alpha_data_minimum;

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[allow(
    unused_macro_rules,
    reason = "AVX-512F arm is used only on x86 targets"
)]
macro_rules! put_alpha_data_execute_architecture {
    (Avx512F, $module:ident, $input:ident, $selection:ident) => {
        super::$module::put_alpha_data_impl::execute($input, &$selection)
    };
    ($arch:ident, $module:ident, $input:ident, $selection:ident) => {
        super::$module::put_alpha_data_impl::execute($input)
    };
}
pub(crate) use put_alpha_data_execute_architecture;

macro_rules! declare_strategies {
    ($mode:ident, $output:ident, $channels:literal, $minimum:literal; $(
        $variant:ident, $module:ident, $cfg:meta, $requires:expr $(, $strategy_minimum:literal)?
    );* $(;)?) => {
        use crate::compute::{Architecture as MaskArch, ExecutionContext as MaskContext};
        use crate::compute::registry::support::{
            InputContract as MaskContract, ModeSupport as MaskSupport,
            OperationId as MaskOperation, OutputModeRule as MaskOutput,
        };
        use crate::compute::pool_cpu::helpers::execution::prepared::Prepared as PreparedMask;
        use super::default::put_alpha_data_impl as mask_scalar;

        pub(crate) const PUT_ALPHA_DATA_SUPPORT: MaskSupport = crate::compute::pool_cpu::ops::put::helpers::put_alpha_strategy::support(
            MaskOperation::PutAlphaData, crate::raster::Mode::$mode,
            MaskOutput::Fixed(crate::raster::Mode::$output),
            &[MaskContract::AlphaMaskLumaPrefix {
                modes: crate::compute::registry::support::PUT_ALPHA_DATA_MASK_MODES,
                normalized: crate::raster::Mode::ImageLuma8,
            }],
            &[$(crate::compute::registry::support::ImplementationSupport::cpu(
                MaskOperation::PutAlphaData, crate::raster::Mode::$mode,
                MaskArch::$variant, cfg!($cfg), $requires,
                crate::compute::registry::support::StrategyGuard::PutAlphaMaskBytes {
                    channels: $channels,
                    minimum_pixels: $crate::compute::pool_cpu::ops::put::helpers::put_alpha_data_strategy::alpha_data_minimum!($minimum $(, $strategy_minimum)?),
                },
            ),)*],
        );

        pub(crate) enum AlphaDataArchitectureStrategy<'a> {
            Default(mask_scalar::Kernel<'a>),
            $(#[cfg($cfg)] $variant(super::$module::put_alpha_data_impl::Kernel<'a>),)*
        }
        pub(crate) type AlphaDataStrategy<'a> = PreparedMask<AlphaDataArchitectureStrategy<'a>>;


        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        #[inline]
        pub(crate) fn prepare_alpha_data<'a>(
            image: &'a mask_scalar::Input,
            mask: super::super::helpers::alpha_mask::MaskStrategy<'a>, ctx: &MaskContext,
        ) -> Result<AlphaDataStrategy<'a>, crate::error::PilError> {
            let input = mask_scalar::prepare(image, mask);
            let selection = PUT_ALPHA_DATA_SUPPORT.select(
                ctx, super::super::helpers::put_alpha_data::facts(&input),
            )?;
            let implementation = match selection.implementation.architecture {
                MaskArch::Default => AlphaDataArchitectureStrategy::Default(input),
                $(#[cfg($cfg)] MaskArch::$variant => AlphaDataArchitectureStrategy::$variant(
                    super::$module::put_alpha_data_impl::prepare(input)?
                ),)*
                _ => return Err(crate::error::PilError::InternalError(
                    "unbound PutAlphaData strategy".into(),
                )),
            };
            Ok(PreparedMask::new(implementation, selection))
        }

        impl AlphaDataStrategy<'_> {
            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            #[inline]
            pub(crate) fn execute(self) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
                let _selection = *self.selection();
                match self.implementation {
                    AlphaDataArchitectureStrategy::Default(input) => mask_scalar::execute(input),
                    $(#[cfg($cfg)] AlphaDataArchitectureStrategy::$variant(input) =>
                        $crate::compute::pool_cpu::ops::put::helpers::put_alpha_data_strategy::put_alpha_data_execute_architecture!(
                            $variant, $module, input, _selection
                        ),)*
                }
            }
        }
    };
}

pub(crate) use declare_strategies;
