//! Architecture declarations shared by native-byte Pad modes.

use crate::compute::registry::support::{
    ImplementationSupport, OperationId, StrategyGuard, StrategySelection,
};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::Mode;

const AVX512F_REQUIRES: &[Architecture] = &[Architecture::Avx512F];

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn selected_architecture(
    selection: &StrategySelection,
    mode: Mode,
) -> Result<Architecture, PilError> {
    let implementation = selection.implementation;
    if implementation.operation == OperationId::Pad
        && implementation.mode == mode
        && implementation.backend == Backend::Cpu
    {
        return Ok(implementation.architecture);
    }
    Err(PilError::InternalError(
        "Pad mode received a mismatched CPU strategy selection".into(),
    ))
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) const fn byte_vector_architectures(
    mode: Mode,
    channels: u8,
) -> [ImplementationSupport; 4] {
    let guard = StrategyGuard::NativeBytes { channels };
    [
        avx512f_architecture(mode, channels, 1),
        ImplementationSupport::cpu(
            OperationId::Pad,
            mode,
            Architecture::Sse2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "sse2"
            )),
            &[Architecture::Sse2],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Pad,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Pad,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            guard,
        ),
    ]
}

/// Declares the exact native-sample Pad candidate for one mode and carrier width.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) const fn avx512f_architecture(
    mode: Mode,
    channels: u8,
    sample_bytes: u8,
) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Pad,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        AVX512F_REQUIRES,
        StrategyGuard::PadAvx512F {
            channels,
            sample_bytes,
        },
    )
}
