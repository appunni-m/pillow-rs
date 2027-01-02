//! `ImageRgba8` band semantics and context-selected architecture strategies.

use super::super::helpers::extract_band_strategy::{declare_into, declare_strategies};
use crate::compute::registry::support::BandIndexRule;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_strategies! {
    ImageRgba8, BandIndexRule::ClampToNative { channels: 4 };
    Ssse3, ssse3, any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "ssse3")),
        &[crate::compute::Architecture::Sse2, crate::compute::Architecture::Ssse3], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 4 }, unsafe;
    Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"),
        &[crate::compute::Architecture::Sse2], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 4 }, safe;
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"),
        &[crate::compute::Architecture::WasmSimd128], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 4 }, safe;
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"),
        &[crate::compute::Architecture::Neon], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 4 }, safe;

}

declare_into!(4, sse2);

use super::super::helpers::put_pixel_strategy::declare_strategies as declare_pixel_strategies;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
declare_pixel_strategies! {
    ImageRgba8, 4;
    single [
        Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2];
        WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128];
        Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon];
    ]
    batch [
        Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2];
        WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128];
        Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon];
    ]
}

use super::super::helpers::put_data_strategy::declare_strategies as declare_data_strategies;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
declare_data_strategies! {
    ImageRgba8, 4, super::super::helpers::put_data::FOUR_BYTE_PAYLOADS;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 64;
    Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2], 0;
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128], 0;
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon], 0;
}

use super::super::helpers::put_alpha_strategy::declare_strategies as declare_alpha_strategies;

// VERIFY: source=reviewed@2027-01-02/neon-rgba-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
declare_alpha_strategies! {
    ImageRgba8, ImageRgba8, 4, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 16;
    Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2];
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128];
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon], 16;
}

use super::super::helpers::put_alpha_data_strategy::declare_strategies as declare_alpha_data_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_data_strategies! {
    ImageRgba8, ImageRgba8, 4, 4;
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon], 16;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"), &[crate::compute::Architecture::Avx512F], 16;
}
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
super::super::helpers::scalar_write_support::declare_scalar_write_support!(
    ImageRgba8, true, false, false,
);
