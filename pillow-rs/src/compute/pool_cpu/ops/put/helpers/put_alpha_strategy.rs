//! One declaration binds scalar alpha semantics to concrete architecture owners.

use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule, RejectionKind,
};
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn minimum_pixels(default: usize, override_value: usize) -> usize {
    if override_value == 0 {
        default
    } else {
        override_value
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn support(
    operation: OperationId,
    mode: Mode,
    output: OutputModeRule,
    inputs: &'static [InputContract],
    architectures: &'static [ImplementationSupport],
) -> ModeSupport {
    match mode {
        Mode::ImageLab8 => ModeSupport::Rejected {
            mode,
            reason: "conversion from LAB to RGBA not supported",
            kind: RejectionKind::ValueError,
        },
        Mode::ImageYCbCr8 => ModeSupport::Rejected {
            mode,
            reason: "conversion from YCbCr to RGBA not supported",
            kind: RejectionKind::ValueError,
        },
        Mode::ImageHsv8 => ModeSupport::Rejected {
            mode,
            reason: "conversion from HSV to RGBA not supported",
            kind: RejectionKind::ValueError,
        },
        Mode::ImageI32 => ModeSupport::Rejected {
            mode,
            reason: "conversion from I to LA not supported",
            kind: RejectionKind::ValueError,
        },
        Mode::ImageF32 => ModeSupport::Rejected {
            mode,
            reason: "conversion from F to LA not supported",
            kind: RejectionKind::ValueError,
        },
        // NO_PILLOW_SUPPORT: native unsigned 16-bit alpha output extends PutAlpha.
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
            ModeSupport::cpu_core_only(
                operation,
                mode,
                output,
                inputs,
                architectures,
                "native unsigned 16-bit alpha output extends Pillow putalpha",
            )
        }
        // NO_PILLOW_SUPPORT: native high-depth alpha output extends PutAlpha.
        Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => ModeSupport::cpu_core_only(
            operation,
            mode,
            output,
            inputs,
            architectures,
            "native high-depth alpha output extends Pillow putalpha",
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
        | Mode::ImageCmyk8 => ModeSupport::cpu(operation, mode, output, inputs, architectures),
    }
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
#[allow(
    unused_macro_rules,
    reason = "AVX-512F arm is used only on x86 targets"
)]
macro_rules! put_alpha_execute_architecture {
    (Avx512F, $module:ident, $input:ident, $selection:ident) => {
        super::$module::put_alpha_impl::execute($input, &$selection)
    };
    ($arch:ident, $module:ident, $input:ident, $selection:ident) => {
        super::$module::put_alpha_impl::execute($input)
    };
}
pub(crate) use put_alpha_execute_architecture;

macro_rules! declare_strategies {
    ($mode:ident, $output:ident, $channels:literal, $minimum:literal; $(
        $variant:ident, $module:ident, $cfg:meta, $requires:expr $(, $minimum_pixels:literal)?
    );* $(;)?) => {
        use crate::compute::{Architecture as AlphaArch, ExecutionContext as AlphaContext};
        use crate::compute::registry::support::{
            ModeSupport as AlphaSupport, OperationId as AlphaOperation,
            OutputModeRule as AlphaOutput,
        };
        use crate::compute::pool_cpu::helpers::execution::prepared::Prepared as PreparedAlpha;
        use super::default::put_alpha_impl as alpha_scalar;

        pub(crate) const PUT_ALPHA_SUPPORT: AlphaSupport =
            $crate::compute::pool_cpu::ops::put::helpers::put_alpha_strategy::support(
            AlphaOperation::PutAlpha, crate::raster::Mode::$mode,
            AlphaOutput::Fixed(crate::raster::Mode::$output), &[],
            &[$(crate::compute::registry::support::ImplementationSupport::cpu(
                AlphaOperation::PutAlpha, crate::raster::Mode::$mode,
                AlphaArch::$variant, cfg!($cfg), $requires,
                crate::compute::registry::support::StrategyGuard::PutAlphaBytes {
                    channels: $channels,
                    minimum_pixels: $crate::compute::pool_cpu::ops::put::helpers::put_alpha_strategy::minimum_pixels(
                        $minimum, 0 $(+ $minimum_pixels)?
                    ),
                },
            ),)*],
        );

        pub(crate) enum AlphaArchitectureStrategy<'a> {
            Default(alpha_scalar::Kernel<'a>),
            $(#[cfg($cfg)] $variant(super::$module::put_alpha_impl::Kernel<'a>),)*
        }
        pub(crate) type AlphaStrategy<'a> = PreparedAlpha<AlphaArchitectureStrategy<'a>>;


        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        #[inline]
        pub(crate) fn prepare_alpha<'a>(
            image: &'a alpha_scalar::Input, alpha: u8, ctx: &AlphaContext,
        ) -> Result<AlphaStrategy<'a>, crate::error::PilError> {
            let input = alpha_scalar::prepare(image, alpha);
            let selection = PUT_ALPHA_SUPPORT.select(
                ctx,
                $crate::compute::pool_cpu::ops::put::helpers::put_alpha::facts(&input),
            )?;
            let implementation = match selection.implementation.architecture {
                AlphaArch::Default => AlphaArchitectureStrategy::Default(input),
                $(#[cfg($cfg)] AlphaArch::$variant => AlphaArchitectureStrategy::$variant(
                    super::$module::put_alpha_impl::prepare(input)
                ),)*
                _ => return Err(crate::error::PilError::InternalError(
                    "unbound PutAlpha strategy".into(),
                )),
            };
            Ok(PreparedAlpha::new(implementation, selection))
        }

        impl AlphaStrategy<'_> {
            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            #[inline]
            pub(crate) fn execute(self) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
                let _selection = *self.selection();
                match self.implementation {
                    AlphaArchitectureStrategy::Default(input) => alpha_scalar::execute(input),
                    $(#[cfg($cfg)] AlphaArchitectureStrategy::$variant(input) =>
                        $crate::compute::pool_cpu::ops::put::helpers::put_alpha_strategy::put_alpha_execute_architecture!(
                            $variant, $module, input, _selection
                        ),)*
                }
            }
        }
    };
}
pub(crate) use declare_strategies;

// Rejected mode/operation pairs retain only their typed support declarations;
// they do not compile placeholder kernels that can never be selected.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
macro_rules! declare_rejected_strategies {
    ($mode:ident, $output:ident $(,)? $(;)?) => {
        pub(crate) const PUT_ALPHA_SUPPORT: crate::compute::registry::support::ModeSupport =
            $crate::compute::pool_cpu::ops::put::helpers::put_alpha_strategy::support(
                crate::compute::registry::support::OperationId::PutAlpha,
                crate::raster::Mode::$mode,
                crate::compute::registry::support::OutputModeRule::Fixed(
                    crate::raster::Mode::$output,
                ),
                &[],
                &[],
            );

        pub(crate) const PUT_ALPHA_DATA_SUPPORT: crate::compute::registry::support::ModeSupport =
            $crate::compute::pool_cpu::ops::put::helpers::put_alpha_strategy::support(
                crate::compute::registry::support::OperationId::PutAlphaData,
                crate::raster::Mode::$mode,
                crate::compute::registry::support::OutputModeRule::Fixed(
                    crate::raster::Mode::$output,
                ),
                &[],
                &[],
            );
    };
}
pub(crate) use declare_rejected_strategies;
