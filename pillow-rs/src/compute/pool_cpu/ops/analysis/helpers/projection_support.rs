//! GetProjection support declarations for exact-mode owners.

use crate::compute::registry::support::{ModeSupport, OperationId, OutputModeRule};
use crate::raster::Mode;

#[derive(Clone, Copy)]
pub(crate) enum SupportKind {
    Pillow,
    CoreOnly,
}

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn mode_support(mode: Mode, kind: SupportKind) -> ModeSupport {
    mode_support_with_architectures(mode, kind, &[])
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn mode_support_with_architectures(
    mode: Mode,
    kind: SupportKind,
    architectures: &'static [crate::compute::registry::support::ImplementationSupport],
) -> ModeSupport {
    match kind {
        SupportKind::Pillow => ModeSupport::cpu(
            OperationId::GetProjection,
            mode,
            OutputModeRule::NoRasterResult,
            &[],
            architectures,
        ),
        SupportKind::CoreOnly => ModeSupport::cpu_core_only(
            OperationId::GetProjection,
            mode,
            OutputModeRule::NoRasterResult,
            &[],
            architectures,
            "native high-depth GetProjection extends the Pillow mode contract",
        ),
    }
}

macro_rules! declare_projection_support {
    ($mode:ident, $kind:ident $(,)?) => {
        // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
        pub(crate) fn get_projection_mode_support() ->
            $crate::compute::registry::support::ModeSupport
        {
            $crate::compute::pool_cpu::ops::analysis::helpers::projection_support::mode_support(
                $crate::raster::Mode::$mode,
                $crate::compute::pool_cpu::ops::analysis::helpers::projection_support::SupportKind::$kind,
            )
        }
    };
}

pub(crate) use declare_projection_support;

macro_rules! declare_avx512f_projection_support {
    ($mode:ident, $kind:ident, $bytes_per_pixel:expr $(,)?) => {
        const GET_PROJECTION_ARCHITECTURES: &[
            $crate::compute::registry::support::ImplementationSupport
        ] = &[$crate::compute::registry::support::ImplementationSupport::cpu(
            $crate::compute::registry::support::OperationId::GetProjection,
            $crate::raster::Mode::$mode,
            $crate::compute::Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[$crate::compute::Architecture::Avx512F],
            $crate::compute::registry::support::StrategyGuard::GetProjectionVectorRow {
                bytes_per_pixel: $bytes_per_pixel,
                minimum_row_bytes: 64,
            },
        )];

        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(crate) fn get_projection_mode_support() ->
            $crate::compute::registry::support::ModeSupport
        {
            $crate::compute::pool_cpu::ops::analysis::helpers::projection_support::mode_support_with_architectures(
                $crate::raster::Mode::$mode,
                $crate::compute::pool_cpu::ops::analysis::helpers::projection_support::SupportKind::$kind,
                GET_PROJECTION_ARCHITECTURES,
            )
        }
    };
}

pub(crate) use declare_avx512f_projection_support;
