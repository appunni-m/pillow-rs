//! Architecture declarations shared by exact-mode native-byte LUT owners.

use crate::compute::Architecture;
use crate::compute::registry::support::{ImplementationSupport, OperationId, StrategyGuard};
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const fn native_byte_lut_architectures(
    operation: OperationId,
    mode: Mode,
    avx512_guard: StrategyGuard,
    vector_guard: StrategyGuard,
) -> [ImplementationSupport; 4] {
    [
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Avx512F,
            cfg!(any(target_arch = "x86", target_arch = "x86_64")),
            &[Architecture::Avx512F],
            avx512_guard,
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
            vector_guard,
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            vector_guard,
        ),
        ImplementationSupport::cpu(
            operation,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            vector_guard,
        ),
    ]
}
