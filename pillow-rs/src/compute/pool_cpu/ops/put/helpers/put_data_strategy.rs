//! Linked source-mode, payload-layout, and concrete native-copy strategies.

// TODO(pillow-rs#3ptb): compare the 64-byte AVX-512F partial-prefix route with
// Default across all 16 eligible modes; remove rows that do not improve full-call latency.

macro_rules! declare_strategies {
    ($mode:ident, $channels:literal, $payloads:expr; $(
        $variant:ident, $module:ident, $cfg:meta, $requires:expr,
        $minimum_data_bytes:literal
    );* $(;)?) => {
        use crate::compute::{Architecture as DataArch, ExecutionContext as DataContext};
        use crate::compute::registry::support::{
            InputContract as DataContract, ModeSupport as DataSupport,
            OperationId as DataOperation, OutputModeRule as DataOutput,
        };
        use crate::compute::pool_cpu::helpers::execution::prepared::Prepared as PreparedData;
        use super::default::put_data_impl as data_scalar;

        const DATA_ARCHITECTURES: &[crate::compute::registry::support::ImplementationSupport] =
            &[$(crate::compute::registry::support::ImplementationSupport::cpu(
                DataOperation::PutData, crate::raster::Mode::$mode,
                DataArch::$variant, cfg!($cfg), $requires,
                if $minimum_data_bytes == 0 {
                    crate::compute::registry::support::StrategyGuard::PutDataNative {
                        channels: $channels, payloads: $payloads,
                    }
                } else {
                    crate::compute::registry::support::StrategyGuard::PutDataNativeAtLeast {
                        channels: $channels, payloads: $payloads,
                        minimum_data_bytes: $minimum_data_bytes,
                    }
                },
            ),)*];

        pub(crate) const PUT_DATA_SUPPORT: DataSupport = DataSupport::cpu(
            DataOperation::PutData, crate::raster::Mode::$mode,
            DataOutput::ByPayload(&super::super::helpers::put_data::outputs(
                crate::raster::Mode::$mode, $channels,
            )),
            &[DataContract::ByteDataPayload {
                modes: super::super::helpers::put_data::PAYLOAD_MODES,
                rejection_reason: super::super::helpers::put_data::UNSUPPORTED_PAYLOAD,
            }],
            DATA_ARCHITECTURES,
        );

        pub(crate) enum DataArchitectureStrategy<'a> {
            Default(data_scalar::Kernel<'a>),
            $(#[cfg($cfg)] $variant(super::$module::put_data_impl::Kernel<'a>),)*
        }
        pub(crate) type DataStrategy<'a> = PreparedData<DataArchitectureStrategy<'a>>;


        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        #[inline]
        pub(crate) fn prepare_data<'a>(
            input: &'a data_scalar::Input, data: &'a [u8], mode: crate::raster::Mode,
            ctx: &DataContext,
        ) -> Result<DataStrategy<'a>, crate::error::PilError> {
            let payload = super::super::helpers::put_data::PayloadLayout::new(mode)?;
            let facts = super::super::helpers::put_data::facts(input, data, mode);
            let selection = PUT_DATA_SUPPORT.select(ctx, facts)?;
            let input = data_scalar::prepare(input, data, payload);
            let implementation = match selection.implementation.architecture {
                DataArch::Default => DataArchitectureStrategy::Default(input),
                $(#[cfg($cfg)] DataArch::$variant => DataArchitectureStrategy::$variant(
                    super::$module::put_data_impl::prepare(input, selection)
                ),)*
                _ => return Err(crate::error::PilError::InternalError(
                    "unbound PutData strategy".into(),
                )),
            };
            Ok(PreparedData::new(implementation, selection))
        }

        impl DataStrategy<'_> {
            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            #[inline]
            pub(crate) fn execute(self) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
                match self.implementation {
                    DataArchitectureStrategy::Default(input) => data_scalar::execute(input),
                    $(#[cfg($cfg)] DataArchitectureStrategy::$variant(input) =>
                        super::$module::put_data_impl::execute(input),)*
                }
            }
        }
    };
}
pub(crate) use declare_strategies;
