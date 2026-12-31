//! Shared assessment for the mode-owned Eval strategy declarations.

use crate::compute::Architecture;
use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::helpers::bytes::native_lut::MINIMUM_VECTOR_BYTES;
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, PaletteKnowledge, RequestFacts,
    StrategyGuard, StrategyInputs, StrategySelection, SupportAssessment,
};
use crate::error::PilError;
use crate::raster::Mode;

pub(crate) const FLOAT_LUT_INPUTS: &[InputContract] = &[
    InputContract::PointFloatLutEntries { channels: 1 },
    InputContract::ExactNativeBytes {
        channels: 1,
        overflow_reason: "Eval native byte dimensions overflowed",
        mismatch_reason: "Eval source byte length did not match its dimensions",
    },
];

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn facts(
    width: u32,
    height: u32,
    byte_len: usize,
    lut_entries: usize,
) -> StrategyInputs {
    StrategyInputs {
        width,
        height,
        byte_len: Some(byte_len),
        palette: PaletteKnowledge::Absent,
        request: RequestFacts::Unspecified,
    }
    .with_eval_lut_entries(lut_entries)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn point_float_facts(
    width: u32,
    height: u32,
    byte_len: usize,
    lut_entries: usize,
) -> StrategyInputs {
    StrategyInputs {
        width,
        height,
        byte_len: Some(byte_len),
        palette: PaletteKnowledge::Absent,
        request: RequestFacts::Unspecified,
    }
    .with_point_float_lut_entries(lut_entries)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn select(
    support: ModeSupport,
    input: StrategyInputs,
    ctx: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    match support.assess(ctx, input)? {
        SupportAssessment::Ready(selection) => Ok(selection),
        SupportAssessment::Rejected { reason, kind, .. } => Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => Err(PilError::InternalError(
            "Eval strategy assessment remained unresolved after materialization".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) const fn cpu_architectures_for(mode: Mode, channels: u8) -> [ImplementationSupport; 4] {
    cpu_architectures_for_operation(OperationId::Eval, mode, channels)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) const fn cpu_architectures_for_operation(
    operation: OperationId,
    mode: Mode,
    channels: u8,
) -> [ImplementationSupport; 4] {
    let avx512f_guard = StrategyGuard::NativePointwiseBytesAtLeast {
        channels,
        minimum_bytes: MINIMUM_VECTOR_BYTES,
    };
    [
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[Architecture::Avx512F],
            avx512f_guard,
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Sse2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "sse2"
            )),
            &[Architecture::Sse2],
            StrategyGuard::NativePointwiseBytes { channels },
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            StrategyGuard::NativePointwiseBytes { channels },
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            StrategyGuard::NativePointwiseBytes { channels },
        ),
    ]
}

/// Declares only the AVX-512F byte-LUT strategy for modes without another
/// architecture-specific Eval implementation.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) const fn avx512f_architecture_for(
    operation: OperationId,
    mode: Mode,
    channels: u8,
) -> [ImplementationSupport; 1] {
    [ImplementationSupport::cpu(
        operation,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::NativePointwiseBytesAtLeast {
            channels,
            minimum_bytes: MINIMUM_VECTOR_BYTES,
        },
    )]
}
