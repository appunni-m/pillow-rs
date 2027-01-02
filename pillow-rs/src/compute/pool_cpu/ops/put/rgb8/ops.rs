//! `ImageRgb8` band semantics and context-selected architecture strategies.

use super::super::helpers::extract_band_strategy::{declare_into, declare_strategies};
use crate::compute::registry::support::BandIndexRule;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_strategies! {
    ImageRgb8, BandIndexRule::RgbWithOpaqueAlpha;
    Ssse3, ssse3, any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "ssse3")),
        &[crate::compute::Architecture::Sse2, crate::compute::Architecture::Ssse3], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 3 }, unsafe;
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"),
        &[crate::compute::Architecture::WasmSimd128], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 3 }, safe;
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"),
        &[crate::compute::Architecture::Neon], crate::compute::registry::support::StrategyGuard::ExtractBandBytes { channels: 3 }, safe;

}

declare_into!(3);

use super::super::helpers::put_pixel_strategy::declare_strategies as declare_pixel_strategies;

/// Executes a uniquely owned write only when the declared Default strategy is selected.
// VERIFY: source=reviewed@2027-01-02/owned-rgb-write; parity=pass@2027-01-02/native-arm64-putpixel; benchmark=pending
pub(crate) fn try_write_in_place(
    image: &mut crate::raster::RgbImage,
    write: super::super::helpers::put_pixel::PixelWrite,
    context: &crate::compute::ExecutionContext,
) -> Result<bool, crate::error::PilError> {
    let selection = PUT_PIXEL_SUPPORT.select(
        context,
        super::super::helpers::put_pixel::facts(image, write),
    )?;
    if selection.implementation.architecture != crate::compute::Architecture::Default {
        return Ok(false);
    }
    super::default::put_pixel_impl::execute_in_place(image, write)?;
    Ok(true)
}

/// Runs the selected Default PutData strategy on uniquely owned RGB storage.
// VERIFY: source=reviewed@2027-01-02/owned-packed-rgb; parity=pass@native-arm64-packed-rgb; benchmark=fail@native-arm64-public-call
pub(crate) fn try_write_data_in_place(
    image: &mut crate::raster::RgbImage,
    data: &[u8],
    lanes: &[u8],
    context: &crate::compute::ExecutionContext,
) -> Result<bool, crate::error::PilError> {
    let facts = super::super::helpers::put_data::facts(image, data, crate::raster::Mode::ImageRgb8);
    let selection = PUT_DATA_SUPPORT.select(context, facts)?;
    if selection.implementation.architecture != crate::compute::Architecture::Default {
        return Ok(false);
    }
    super::default::put_data_impl::execute_in_place(image, data, lanes)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
declare_pixel_strategies! {
    ImageRgb8, 3;
    single [
        Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2];
        WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128];
        Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon];
    ]
    batch [
    ]
}

use super::super::helpers::put_data_strategy::declare_strategies as declare_data_strategies;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
declare_data_strategies! {
    ImageRgb8, 3, super::super::helpers::put_data::THREE_BYTE_PAYLOADS;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 64;
    Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2], 0;
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128], 0;
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon], 0;
}

use super::super::helpers::put_alpha_strategy::declare_strategies as declare_alpha_strategies;

// VERIFY: source=reviewed@2027-01-02/neon-putalpha; parity=pass@native-arm64-putalpha-blocks; benchmark=pass@native-arm64-putalpha-1024x768
declare_alpha_strategies! {
    ImageRgb8, ImageRgba8, 3, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 16;
    Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2];
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128];
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon], 16;
}

use super::super::helpers::put_alpha_data_strategy::declare_strategies as declare_alpha_data_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_data_strategies! {
    ImageRgb8, ImageRgba8, 3, 4;
    Sse2, sse2, all(any(target_arch = "x86", target_arch = "x86_64"), target_feature = "sse2"), &[crate::compute::Architecture::Sse2];
    WasmSimd128, wasm_simd128, all(target_arch = "wasm32", target_feature = "simd128"), &[crate::compute::Architecture::WasmSimd128];
    Neon, neon, all(target_arch = "aarch64", target_feature = "neon"), &[crate::compute::Architecture::Neon], 16;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"), &[crate::compute::Architecture::Avx512F], 16;
}
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
super::super::helpers::scalar_write_support::declare_scalar_write_support!(
    ImageRgb8, true, false, false,
);
