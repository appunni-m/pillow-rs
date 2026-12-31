//! Architecture declarations shared by exact-mode Transform strategies.

use crate::compute::Architecture;
use crate::compute::pool_cpu::ops::rotate::helpers::vector_interpolation::LANES;
use crate::compute::registry::support::{ImplementationSupport, OperationId, StrategyGuard};
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) const fn architectures(mode: Mode, channels: u8) -> [ImplementationSupport; 5] {
    for_mode(mode, channels, false)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const fn affine_bilinear_architectures(
    mode: Mode,
    channels: u8,
) -> [ImplementationSupport; 8] {
    let x86_fma_target = cfg!(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx",
        target_feature = "fma"
    ));
    let standard = for_mode(mode, channels, !x86_fma_target);
    let fma_guard = StrategyGuard::TransformByteKernels {
        channels,
        minimum_output_width: 0,
        affine_nearest: true,
        affine_bilinear: true,
        projective_nearest: true,
    };
    [
        standard[0],
        standard[1],
        standard[2],
        standard[3],
        standard[4],
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::AvxFma,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx",
                target_feature = "fma"
            )),
            &[Architecture::AvxFma],
            fma_guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Avx2Fma,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx2",
                target_feature = "fma"
            )),
            &[Architecture::Avx2Fma],
            fma_guard,
        ),
        avx512f_affine_bilinear_architecture(mode, channels),
    ]
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const fn avx512f_affine_bilinear_architecture(
    mode: Mode,
    channels: u8,
) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformByteKernels {
            channels,
            minimum_output_width: LANES as u32,
            affine_nearest: false,
            affine_bilinear: true,
            projective_nearest: false,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_f32_affine_bilinear_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformF32AffineBilinear {
            minimum_output_width: LANES as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_f32_projective_bilinear_architecture(
    mode: Mode,
) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformF32ProjectiveBilinear {
            minimum_output_width: LANES as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const fn avx512f_f32_mesh_bilinear_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformF32MeshBilinear {
            minimum_record_width: LANES as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const fn avx512f_f32_mesh_nearest_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformF32MeshNearest {
            minimum_record_width: (LANES * 2) as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_i32_affine_bilinear_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformI32AffineBilinear {
            minimum_output_width: LANES as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_i32_affine_nearest_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformI32AffineNearest {
            minimum_output_width: (LANES * 2) as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_i32_projective_bilinear_architecture(
    mode: Mode,
) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformI32ProjectiveBilinear {
            minimum_output_width: LANES as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_i32_projective_nearest_architecture(
    mode: Mode,
) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformI32ProjectiveNearest {
            minimum_output_width: (LANES * 2) as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_i32_mesh_bilinear_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformI32MeshBilinear {
            minimum_record_width: LANES as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn avx512f_i32_mesh_nearest_architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Transform,
        mode,
        Architecture::Avx512F,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        &[Architecture::Avx512F],
        StrategyGuard::TransformI32MeshNearest {
            minimum_record_width: (LANES * 2) as u32,
        },
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const fn nearest_plus_avx512f_affine_bilinear_architectures(
    mode: Mode,
    channels: u8,
) -> [ImplementationSupport; 6] {
    let standard = for_mode(mode, channels, false);
    [
        standard[0],
        standard[1],
        standard[2],
        standard[3],
        standard[4],
        avx512f_affine_bilinear_architecture(mode, channels),
    ]
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) const fn i16_affine_architectures(mode: Mode) -> [ImplementationSupport; 7] {
    let guard = StrategyGuard::TransformI16Affine {
        nearest: true,
        bilinear: true,
    };
    [
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Avx2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx2",
                not(all(target_feature = "avx", target_feature = "fma"))
            )),
            &[Architecture::Avx2],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Avx,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx",
                not(target_feature = "fma")
            )),
            &[Architecture::Avx],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Sse2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "sse2",
                not(target_feature = "avx"),
                not(all(target_feature = "avx", target_feature = "fma"))
            )),
            &[Architecture::Sse2],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::AvxFma,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx",
                target_feature = "fma"
            )),
            &[Architecture::AvxFma],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Avx2Fma,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx2",
                target_feature = "fma"
            )),
            &[Architecture::Avx2Fma],
            guard,
        ),
    ]
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
const fn for_mode(mode: Mode, channels: u8, affine_bilinear: bool) -> [ImplementationSupport; 5] {
    let guard = StrategyGuard::TransformByteKernels {
        channels,
        minimum_output_width: 0,
        affine_nearest: true,
        affine_bilinear,
        projective_nearest: true,
    };
    [
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Avx2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx2"
            )),
            &[Architecture::Avx2],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Avx,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "avx"
            )),
            &[Architecture::Avx],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Sse2,
            cfg!(all(
                any(target_arch = "x86", target_arch = "x86_64"),
                target_feature = "sse2",
                not(target_feature = "avx")
            )),
            &[Architecture::Sse2],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::Neon,
            cfg!(all(target_arch = "aarch64", target_feature = "neon")),
            &[Architecture::Neon],
            guard,
        ),
        ImplementationSupport::cpu(
            OperationId::Transform,
            mode,
            Architecture::WasmSimd128,
            cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
            &[Architecture::WasmSimd128],
            guard,
        ),
    ]
}
