//! Shared mode-strategy assessment for native palette remapping.

use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OperationInputs, StrategyGuard,
    StrategySelection, SupportAssessment,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::Mode;

// A widened dword table lets baseline AVX-512F use one gather per sixteen input
// bytes; no AVX-512BW/VBMI byte permutation is required. All vector routes need
// one complete 16-byte block. Keep AVX-512F only if full-call latency beats
// Default after parity and native receipts are verified.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) const fn palette_remap_architectures(mode: Mode) -> [ImplementationSupport; 4] {
    let operation = OperationId::RemapPalette;
    let guard = StrategyGuard::NativePointwiseBytesAtLeast {
        channels: 1,
        minimum_bytes: 16,
    };
    [
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[Architecture::Avx512F],
            guard,
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Ssse3,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[Architecture::Ssse3],
            guard,
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            guard,
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            guard,
        ),
    ]
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn select(
    support: ModeSupport,
    input: OperationInputs<'_>,
    ctx: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    match support.assess(ctx, input.facts())? {
        SupportAssessment::Ready(selection) => Ok(selection),
        SupportAssessment::Rejected { reason, kind, .. } => Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => Err(PilError::InternalError(
            "RemapPalette strategy remained unresolved after raster materialization".into(),
        )),
    }
}
